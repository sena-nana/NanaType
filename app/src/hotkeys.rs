use nanatype_core::Cmd;
use nanatype_settings::{Hotkey, InputKey, Refusal, Settings};

use crate::msg::{
    ChatMsg, EditorMsg, InteractMsg, LyricsMsg, Msg, ProfileMsg, ScriptMsg, SettingsMsg, Tool,
    WindowMsg,
};
use crate::windows::{AppWindow, OverlayId};

/// Global (system-wide) shortcut actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlobalAction {
    /// Bring the input window forward.
    Summon,
    /// Open the one-line quick input bar.
    QuickInput,
    Continue,
    Skip,
    Clear,
    ToggleMode,
    ToggleOverlays,
    ShowChat,
    ReplyLatest,
    QuickPhrases,
    ToggleLock,
    Replay,
    ToggleHistory,
    NextCharacter,
    PrevCharacter,
    NextProfile,
    ToggleLyrics,
    /// Start a danmaku vote, or end the one running.
    ToggleVote,
    /// Play the next song request.
    NextSong,
    /// Start, pause or resume the countdown.
    ToggleCountdown,
    CounterUp,
    CounterDown,
    /// Quick phrase `n` (Settings › Assets), inserted or sent like its menu
    /// item. Not in [`Self::ALL`]: phrases come and go with the settings.
    Phrase(usize),
    /// Switch to character `n` (Settings › General). Not in [`Self::ALL`].
    Character(usize),
    /// Switch to the profile of hotkey entry `n` (`hotkeys.profiles`). Not
    /// in [`Self::ALL`].
    Profile(usize),
}

impl GlobalAction {
    /// The fixed actions, in the order the Hotkeys page lists them.
    pub const ALL: [Self; 22] = [
        Self::Summon,
        Self::QuickInput,
        Self::ShowChat,
        Self::ReplyLatest,
        Self::QuickPhrases,
        Self::Continue,
        Self::Skip,
        Self::Clear,
        Self::Replay,
        Self::ToggleMode,
        Self::ToggleOverlays,
        Self::ToggleHistory,
        Self::ToggleLock,
        Self::ToggleLyrics,
        Self::NextCharacter,
        Self::PrevCharacter,
        Self::NextProfile,
        Self::ToggleVote,
        Self::NextSong,
        Self::ToggleCountdown,
        Self::CounterUp,
        Self::CounterDown,
    ];

    /// Whether the action brings the input window forward. On Windows the
    /// hotkey thread raises it, while it holds the foreground right.
    pub fn raises_input(self) -> bool {
        matches!(
            self,
            Self::Summon
                | Self::QuickInput
                | Self::ShowChat
                | Self::ReplyLatest
                | Self::QuickPhrases
        )
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Self::Summon => "hotkeys-summon",
            Self::QuickInput => "hotkeys-quick-summon",
            Self::Continue => "hotkeys-continue",
            Self::Skip => "hotkeys-skip",
            Self::Clear => "hotkeys-clear",
            Self::ToggleMode => "hotkeys-toggle-mode",
            Self::ToggleOverlays => "hotkeys-toggle-overlays",
            Self::ShowChat => "hotkeys-show-chat",
            Self::ReplyLatest => "hotkeys-reply-latest",
            Self::QuickPhrases => "hotkeys-quick-phrases",
            Self::ToggleLock => "hotkeys-toggle-lock",
            Self::Replay => "hotkeys-replay",
            Self::ToggleHistory => "hotkeys-toggle-history",
            Self::ToggleLyrics => "hotkeys-toggle-lyrics",
            Self::NextCharacter => "hotkeys-next-character",
            Self::PrevCharacter => "hotkeys-prev-character",
            Self::NextProfile => "hotkeys-next-profile",
            Self::ToggleVote => "hotkeys-toggle-vote",
            Self::NextSong => "hotkeys-next-song",
            Self::ToggleCountdown => "hotkeys-toggle-countdown",
            Self::CounterUp => "hotkeys-counter-up",
            Self::CounterDown => "hotkeys-counter-down",
            Self::Phrase(_) => "assets-phrase-hotkey",
            Self::Character(_) => "general-character-hotkey",
            Self::Profile(_) => "profile-hotkey",
        }
    }

    /// Every action a chord can be bound to: the fixed ones and one per
    /// profile (all global), then one per quick phrase and one per character
    /// (which come with the profile in use).
    pub fn all_in(s: &Settings) -> impl Iterator<Item = Self> + '_ {
        Self::ALL
            .into_iter()
            .chain((0..s.hotkeys.profiles.len()).map(Self::Profile))
            .chain((0..s.assets.phrases.len()).map(Self::Phrase))
            .chain((0..s.general.characters.len()).map(Self::Character))
    }

    /// The bindings a profile brings, its phrases' and characters'.
    fn comes_with_profile(self) -> bool {
        matches!(self, Self::Phrase(_) | Self::Character(_))
    }

    /// The profile's bindings whose chord an earlier one has: global
    /// hotkeys win, then phrases and characters in list order. They stay in
    /// the settings but are not registered while the clash lasts.
    pub fn clashes(s: &Settings) -> Vec<(Self, Hotkey)> {
        let mut taken = std::collections::HashSet::new();
        let mut clashes = Vec::new();
        for action in Self::all_in(s) {
            let Some(chord) = action.get(s) else {
                continue;
            };
            if !taken.insert(chord.clone()) && action.comes_with_profile() {
                clashes.push((action, chord.clone()));
            }
        }
        clashes
    }

    /// The clashes `next` has that `before` did not: what a profile switch
    /// brings.
    pub fn new_clashes(before: &Settings, next: &Settings) -> Vec<Self> {
        let before = Self::clashes(before);
        Self::clashes(next)
            .into_iter()
            .filter(|clash| !before.contains(clash))
            .map(|(action, _)| action)
            .collect()
    }

    /// What an action does when it is just a message: everything but the
    /// actions that raise the input window and the playback keys.
    pub fn message(self) -> Option<Msg> {
        Some(match self {
            Self::ToggleLock => Msg::Settings(SettingsMsg::ToggleOverlaysLock),
            Self::Replay => Msg::Core(Cmd::Replay),
            Self::ToggleHistory => {
                Msg::Window(WindowMsg::Toggle(AppWindow::Overlay(OverlayId::History)))
            }
            Self::ToggleLyrics => Msg::Lyrics(LyricsMsg::ToggleEnabled),
            Self::NextCharacter => Msg::Settings(SettingsMsg::CycleCharacter(1)),
            Self::PrevCharacter => Msg::Settings(SettingsMsg::CycleCharacter(-1)),
            Self::Character(i) => Msg::Settings(SettingsMsg::SelectCharacter(i)),
            Self::NextProfile => Msg::Profile(ProfileMsg::Next),
            Self::ToggleVote => Msg::Interact(InteractMsg::ToggleVote),
            Self::NextSong => Msg::Interact(InteractMsg::NextSong),
            Self::ToggleCountdown => Msg::Interact(InteractMsg::ToggleCountdown),
            Self::CounterUp => Msg::Settings(SettingsMsg::BumpCounter(1)),
            Self::CounterDown => Msg::Settings(SettingsMsg::BumpCounter(-1)),
            _ => return None,
        })
    }

    pub fn get(self, s: &Settings) -> Option<&Hotkey> {
        let h = &s.hotkeys;
        match self {
            Self::Summon => h.summon.as_ref(),
            Self::QuickInput => h.quick_input.as_ref(),
            Self::Continue => h.continue_.as_ref(),
            Self::Skip => h.skip.as_ref(),
            Self::Clear => h.clear.as_ref(),
            Self::ToggleMode => h.toggle_mode.as_ref(),
            Self::ToggleOverlays => h.toggle_overlays.as_ref(),
            Self::ShowChat => h.show_chat.as_ref(),
            Self::ReplyLatest => h.reply_latest.as_ref(),
            Self::QuickPhrases => h.quick_phrases.as_ref(),
            Self::ToggleLock => h.toggle_lock.as_ref(),
            Self::Replay => h.replay.as_ref(),
            Self::ToggleHistory => h.toggle_history.as_ref(),
            Self::ToggleLyrics => h.toggle_lyrics.as_ref(),
            Self::NextCharacter => h.next_character.as_ref(),
            Self::PrevCharacter => h.prev_character.as_ref(),
            Self::NextProfile => h.next_profile.as_ref(),
            Self::ToggleVote => h.toggle_vote.as_ref(),
            Self::NextSong => h.next_song.as_ref(),
            Self::ToggleCountdown => h.toggle_countdown.as_ref(),
            Self::CounterUp => h.counter_up.as_ref(),
            Self::CounterDown => h.counter_down.as_ref(),
            Self::Phrase(i) => s.assets.phrases.get(i)?.hotkey.as_ref(),
            Self::Character(i) => s.general.characters.get(i)?.hotkey.as_ref(),
            Self::Profile(i) => s.hotkeys.profiles.get(i)?.hotkey.as_ref(),
        }
    }

    /// The binding a fresh install has.
    pub fn default_binding(self) -> Option<Hotkey> {
        match self {
            Self::Phrase(_) | Self::Character(_) | Self::Profile(_) => None,
            _ => Self::get(self, &Settings::default()).cloned(),
        }
    }

    pub fn set(self, s: &mut Settings, value: Option<Hotkey>) {
        if let Self::Phrase(i) = self {
            if let Some(p) = s.assets.phrases.get_mut(i) {
                p.hotkey = value;
            }
            return;
        }
        if let Self::Character(i) = self {
            if let Some(c) = s.general.characters.get_mut(i) {
                c.hotkey = value;
            }
            return;
        }
        if let Self::Profile(i) = self {
            if let Some(p) = s.hotkeys.profiles.get_mut(i) {
                p.hotkey = value;
            }
            return;
        }
        let h = &mut s.hotkeys;
        *match self {
            Self::Summon => &mut h.summon,
            Self::QuickInput => &mut h.quick_input,
            Self::Continue => &mut h.continue_,
            Self::Skip => &mut h.skip,
            Self::Clear => &mut h.clear,
            Self::ToggleMode => &mut h.toggle_mode,
            Self::ToggleOverlays => &mut h.toggle_overlays,
            Self::ShowChat => &mut h.show_chat,
            Self::ReplyLatest => &mut h.reply_latest,
            Self::QuickPhrases => &mut h.quick_phrases,
            Self::ToggleLock => &mut h.toggle_lock,
            Self::Replay => &mut h.replay,
            Self::ToggleHistory => &mut h.toggle_history,
            Self::ToggleLyrics => &mut h.toggle_lyrics,
            Self::NextCharacter => &mut h.next_character,
            Self::PrevCharacter => &mut h.prev_character,
            Self::NextProfile => &mut h.next_profile,
            Self::ToggleVote => &mut h.toggle_vote,
            Self::NextSong => &mut h.next_song,
            Self::ToggleCountdown => &mut h.toggle_countdown,
            Self::CounterUp => &mut h.counter_up,
            Self::CounterDown => &mut h.counter_down,
            Self::Phrase(_) | Self::Character(_) | Self::Profile(_) => {
                unreachable!("handled above")
            }
        } = value;
    }
}

/// Anything a chord can be bound to: a system-wide hotkey, or one of the
/// input window's own keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shortcut {
    Global(GlobalAction),
    Input(InputKey),
}

impl Shortcut {
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Global(a) => a.label_key(),
            Self::Input(k) => match k {
                InputKey::Send => "tb-send",
                InputKey::Newline => "cheat-newline",
                InputKey::RecallPrev => "hotkeys-recall-prev",
                InputKey::RecallNext => "hotkeys-recall-next",
                InputKey::Hide => "cheat-hide",
                InputKey::Bold => "tb-bold",
                InputKey::Italic => "tb-italic",
                InputKey::Underline => "tb-underline",
                InputKey::ChatPrev => "hotkeys-chat-prev",
                InputKey::ChatNext => "hotkeys-chat-next",
                InputKey::Reply => "hotkeys-reply",
                InputKey::Mention => "hotkeys-mention",
                InputKey::CancelReply => "chat-reply-cancel",
                InputKey::ToggleChat => "hotkeys-toggle-chat",
                InputKey::Phrases => "hotkeys-phrases-panel",
                InputKey::Stickers => "hotkeys-stickers-panel",
                InputKey::ScriptPrev => "hotkeys-script-prev",
                InputKey::ScriptNext => "hotkeys-script-next",
            },
        }
    }

    /// Every bindable action. A chord belongs to one of them only: a global
    /// hotkey takes its chord system-wide, so an input key sharing it would
    /// never fire.
    pub fn all_in(s: &Settings) -> impl Iterator<Item = Self> + '_ {
        GlobalAction::all_in(s)
            .map(Self::Global)
            .chain(InputKey::ALL.into_iter().map(Self::Input))
    }

    pub fn get(self, s: &Settings) -> Option<&Hotkey> {
        match self {
            Self::Global(a) => a.get(s),
            Self::Input(k) => k.get(&s.hotkeys.input),
        }
    }

    pub fn set(self, s: &mut Settings, value: Option<Hotkey>) {
        match self {
            Self::Global(a) => a.set(s, value),
            Self::Input(k) => *k.slot(&mut s.hotkeys.input) = value,
        }
    }

    /// Bind `value` here, taking it from whichever action had it.
    pub fn bind(self, s: &mut Settings, value: Option<Hotkey>) {
        if let Some(chord) = &value {
            let taken: Vec<Self> = Self::all_in(s)
                .filter(|o| *o != self && o.get(s) == Some(chord))
                .collect();
            for other in taken {
                other.set(s, None);
            }
        }
        self.set(s, value);
    }

    pub fn default_binding(self) -> Option<Hotkey> {
        match self {
            Self::Global(a) => a.default_binding(),
            Self::Input(k) => k.default_binding(),
        }
    }

    /// Why `hotkey` may not be bound here: it would swallow typing, take a
    /// chord the system or editor uses, or take the send key's Enter.
    pub fn refusal(self, hotkey: &Hotkey) -> Option<Refusal> {
        match self {
            Self::Global(_) => hotkey.refusal_global(false),
            Self::Input(k) => k.refusal(hotkey),
        }
    }

    /// What a refusal says, for this kind of shortcut.
    pub fn refusal_key(self, refusal: Refusal) -> &'static str {
        match (refusal, self) {
            (Refusal::Types, Self::Global(_)) => "hotkeys-unsafe",
            (Refusal::Types, Self::Input(_)) => "hotkeys-unsafe-local",
            (Refusal::Reserved, _) => "hotkeys-reserved",
            (Refusal::SendOnly, _) => "hotkeys-send-only",
        }
    }
}

/// What an input window key does.
pub fn input_message(key: InputKey) -> Msg {
    match key {
        InputKey::Send => Msg::Core(Cmd::Send),
        InputKey::Newline => Msg::Editor(EditorMsg::InsertNewline),
        InputKey::RecallPrev => Msg::Core(Cmd::Recall(-1)),
        InputKey::RecallNext => Msg::Core(Cmd::Recall(1)),
        InputKey::Hide => Msg::Window(WindowMsg::HideInput),
        InputKey::Bold => Msg::Editor(EditorMsg::Tool(Tool::Bold)),
        InputKey::Italic => Msg::Editor(EditorMsg::Tool(Tool::Italic)),
        InputKey::Underline => Msg::Editor(EditorMsg::Tool(Tool::Underline)),
        InputKey::ChatPrev => Msg::Chat(ChatMsg::Select(-1)),
        InputKey::ChatNext => Msg::Chat(ChatMsg::Select(1)),
        InputKey::Reply => Msg::Chat(ChatMsg::MentionSelected { reply: true }),
        InputKey::Mention => Msg::Chat(ChatMsg::MentionSelected { reply: false }),
        InputKey::CancelReply => Msg::Chat(ChatMsg::ClearReply),
        InputKey::ToggleChat => Msg::Chat(ChatMsg::Toggle),
        InputKey::Phrases => Msg::Window(WindowMsg::ToggleInputPopup(
            crate::ui::InputPopupPanel::Phrases,
        )),
        InputKey::Stickers => Msg::Window(WindowMsg::ToggleInputPopup(
            crate::ui::InputPopupPanel::Stickers,
        )),
        InputKey::ScriptPrev => Msg::Script(ScriptMsg::Back),
        InputKey::ScriptNext => Msg::Script(ScriptMsg::Skip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_hotkeys_win_over_a_profile_s_phrases_and_characters() {
        let mut s = Settings::default();
        let f8 = Hotkey::bare("F8");
        let f2 = Hotkey::bare("F2");
        s.hotkeys.profiles.push(nanatype_settings::ProfileHotkey {
            id: "p1".into(),
            name: "Karaoke".into(),
            hotkey: Some(f2.clone()),
        });
        s.assets.phrases = vec![
            nanatype_settings::QuickPhrase {
                label: "hi".into(),
                markup: "hi".into(),
                send: false,
                hotkey: Some(f8.clone()),
            },
            nanatype_settings::QuickPhrase {
                label: "bye".into(),
                markup: "bye".into(),
                send: false,
                hotkey: Some(Hotkey::bare("F3")),
            },
        ];
        s.general.characters[0].hotkey = Some(Hotkey::bare("F3"));
        s.general.characters.push(nanatype_settings::Character {
            hotkey: Some(f2.clone()),
            ..Default::default()
        });
        // Summon keeps F8 and the profile F2; between the phrase and the
        // character the earlier in the list keeps F3.
        assert_eq!(
            GlobalAction::clashes(&s),
            [
                (GlobalAction::Phrase(0), f8),
                (GlobalAction::Character(0), Hotkey::bare("F3")),
                (GlobalAction::Character(1), f2.clone()),
            ]
        );
        assert_eq!(GlobalAction::Profile(0).get(&s), Some(&f2));
        let mut none = s.clone();
        none.assets.phrases.clear();
        none.general.characters.truncate(1);
        none.general.characters[0].hotkey = None;
        assert_eq!(
            GlobalAction::new_clashes(&none, &s),
            [
                GlobalAction::Phrase(0),
                GlobalAction::Character(0),
                GlobalAction::Character(1)
            ]
        );
        assert!(GlobalAction::new_clashes(&s, &s).is_empty());
        GlobalAction::Profile(0).set(&mut s, None);
        assert_eq!(s.hotkeys.profiles[0].hotkey, None);
        assert_eq!(GlobalAction::clashes(&s).len(), 2);
    }

    #[test]
    fn new_actions_dispatch_their_messages() {
        assert!(matches!(
            GlobalAction::Replay.message(),
            Some(Msg::Core(Cmd::Replay))
        ));
        assert!(matches!(
            GlobalAction::ToggleHistory.message(),
            Some(Msg::Window(WindowMsg::Toggle(AppWindow::Overlay(
                OverlayId::History
            ))))
        ));
        assert!(matches!(
            GlobalAction::ToggleLock.message(),
            Some(Msg::Settings(SettingsMsg::ToggleOverlaysLock))
        ));
        assert!(matches!(
            GlobalAction::NextCharacter.message(),
            Some(Msg::Settings(SettingsMsg::CycleCharacter(1)))
        ));
        assert!(matches!(
            GlobalAction::PrevCharacter.message(),
            Some(Msg::Settings(SettingsMsg::CycleCharacter(-1)))
        ));
        assert!(matches!(
            GlobalAction::Character(0).message(),
            Some(Msg::Settings(SettingsMsg::SelectCharacter(0)))
        ));
        assert!(matches!(
            GlobalAction::CounterUp.message(),
            Some(Msg::Settings(SettingsMsg::BumpCounter(1)))
        ));
        assert!(matches!(
            GlobalAction::CounterDown.message(),
            Some(Msg::Settings(SettingsMsg::BumpCounter(-1)))
        ));
        assert!(matches!(
            GlobalAction::NextProfile.message(),
            Some(Msg::Profile(ProfileMsg::Next))
        ));
        // Raising and playback actions are the app's own.
        assert!(GlobalAction::Summon.message().is_none());
        assert!(GlobalAction::Continue.message().is_none());
    }

    #[test]
    fn character_hotkeys_bind_like_the_fixed_ones() {
        let mut s = Settings::default();
        s.general.characters.push(Default::default());
        let chord = Hotkey::ctrl("Digit2");
        Shortcut::Global(GlobalAction::NextCharacter).bind(&mut s, Some(chord.clone()));
        Shortcut::Global(GlobalAction::Character(1)).bind(&mut s, Some(chord.clone()));
        assert_eq!(s.general.characters[1].hotkey.as_ref(), Some(&chord));
        assert_eq!(GlobalAction::NextCharacter.get(&s), None, "taken over");
        assert!(GlobalAction::all_in(&s).any(|a| a == GlobalAction::Character(1)));
        for action in GlobalAction::ALL {
            assert_eq!(
                action.default_binding(),
                action.get(&Settings::default()).cloned()
            );
        }
    }
}
