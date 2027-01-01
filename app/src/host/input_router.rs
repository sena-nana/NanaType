//! Input routing, keybindings, hotkey capture, and dictation fencing.

use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use nana_ui::RuntimeProgramContext;
use nana_ui_platform::{InputPayload, KeyState, WindowId};
use nanatype_settings::{Hotkey, InputKey, InputKeys};

use crate::app::App;
use crate::msg::{EditorMsg, Msg, Shortcut, SpeechMsg, WindowMsg, input_message};
use crate::services::sounds::Keystroke;
use crate::ui::{InputPopupPanel, Ui};
use crate::windows::{AppWindow, OverlayId};

enum DismissedLayer {
    ClosePrompt,
    Popup,
    ScriptForm,
}

/// Topmost Input layer to dismiss (`close_prompt` -> `input_popup` -> `script_form`).
fn dismiss_input_layer(ui: Ui) -> Option<DismissedLayer> {
    if ui.input.close_prompt_open.get_untracked() {
        return Some(DismissedLayer::ClosePrompt);
    }
    if ui.input.popup.get_untracked().is_open() {
        return Some(DismissedLayer::Popup);
    }
    if ui.input.script_form.with_untracked(Option::is_some)
        && !ui.input.script_window_open.get_untracked()
    {
        return Some(DismissedLayer::ScriptForm);
    }
    None
}

const KEYSTROKE_DEDUP: Duration = Duration::from_millis(40);

pub(super) fn is_modifier(code: &str) -> bool {
    matches!(
        code,
        "ShiftLeft"
            | "ShiftRight"
            | "ControlLeft"
            | "ControlRight"
            | "AltLeft"
            | "AltRight"
            | "MetaLeft"
            | "MetaRight"
            | "Fn"
    )
}

/// The quick bar's own key ahead of its field: Esc hides it.
pub fn quick_key(key: &nana_ui::KeyInput) -> Option<Msg> {
    (key.state == KeyState::Pressed && chord_of(key) == Hotkey::bare("Escape"))
        .then_some(Msg::QuickHide)
}

/// Send from the quick bar when the configured send key is not plain Enter.
pub fn quick_send_key(key: &nana_ui::KeyInput, ui: Ui) -> Option<Msg> {
    if key.state != KeyState::Pressed {
        return None;
    }
    let chord = chord_of(key);
    if chord == Hotkey::bare("Enter") {
        return None;
    }
    let send = ui
        .chrome
        .settings
        .with_untracked(|s| s.hotkeys.input.send.clone());
    (send.as_ref() == Some(&chord)).then(|| Msg::QuickSend(ui.input.quick_text.get_untracked()))
}

/// Whether a dispatched shortcut mutates the draft (and should therefore
/// fence active speech dictation and dismiss an open input popup).
pub(super) fn msg_mutates_draft(msg: &Msg) -> bool {
    !matches!(
        msg,
        Msg::Editor(EditorMsg::Complete(_))
            | Msg::Chat(
                crate::msg::ChatMsg::Select(_)
                    | crate::msg::ChatMsg::Toggle
                    | crate::msg::ChatMsg::ClearReply
            )
            | Msg::Window(WindowMsg::HideInput | WindowMsg::ToggleInputPopup(_))
            | Msg::Script(crate::msg::ScriptMsg::Back | crate::msg::ScriptMsg::Skip)
    )
}

/// Input window key handler registered on the rich editor.
pub(super) fn key_policy(
    post: RuntimeProgramContext<Msg>,
    ui: Ui,
    input_keys: Arc<RwLock<InputKeys>>,
) -> impl FnMut(&nana_ui::KeyInput) -> bool + Send + 'static {
    move |key| {
        let (completing, enter_accepts) = if ui.input.completion_at.with_untracked(Option::is_some)
        {
            ui.input.completion.with_untracked(|c| {
                c.as_ref()
                    .map_or((false, false), |c| (true, c.enter_accepts()))
            })
        } else {
            (false, false)
        };
        let action = {
            let keys = input_keys.read().unwrap_or_else(|e| e.into_inner());
            input_key(key, completing, enter_accepts, &keys)
        };
        let mutates_draft = match &action {
            Some((msg, _)) => msg_mutates_draft(msg),
            None => key_may_edit_draft(key),
        };
        if mutates_draft {
            ui.input.draft_fence.with_untracked(|f| f.bump_version());
            if ui.media.speech.with_untracked(|s| s.phase.active()) {
                post.dispatch(Msg::Speech(SpeechMsg::Edit));
            }
            if ui.input.popup.get_untracked().is_open() {
                post.dispatch(Msg::Window(crate::msg::WindowMsg::SetInputPopup(
                    InputPopupPanel::None,
                )));
            }
        }
        let Some((message, consumed)) = action else {
            return false;
        };
        if matches!(message, Msg::Window(WindowMsg::HideInput))
            && let Some(layer) = dismiss_input_layer(ui)
        {
            match layer {
                DismissedLayer::ClosePrompt => ui.input.close_prompt_open.set(false),
                DismissedLayer::Popup => {
                    post.dispatch(Msg::Window(crate::msg::WindowMsg::SetInputPopup(
                        InputPopupPanel::None,
                    )));
                }
                DismissedLayer::ScriptForm => {
                    post.dispatch(Msg::Script(crate::msg::ScriptMsg::CancelImport));
                }
            }
            return true;
        }
        post.dispatch(message);
        consumed
    }
}

/// Update `ui.input.draft_fence` synchronously for IME composition events while a draft
/// editor is focused. Returns true when active dictation should pause.
pub fn fence_speech_composition(ui: Ui, payload: &InputPayload, draft_focused: bool) -> bool {
    if !draft_focused {
        ui.input
            .draft_fence
            .with_untracked(|f| f.set_composing(false));
        return false;
    }
    let InputPayload::Composition(comp) = payload else {
        return false;
    };
    let active_edit = ui.input.draft_fence.with_untracked(|f| match comp {
        nana_ui_platform::CompositionInput::Start
        | nana_ui_platform::CompositionInput::Update { .. }
        | nana_ui_platform::CompositionInput::DeleteSurrounding { .. } => {
            f.set_composing(true);
            true
        }
        nana_ui_platform::CompositionInput::Commit(_) => {
            f.bump_version();
            f.set_composing(false);
            true
        }
        _ => {
            f.set_composing(false);
            false
        }
    });
    active_edit && ui.media.speech.with_untracked(|s| s.phase.active())
}

/// Pure navigation/copy/escape keys never mutate the draft and leave dictation
/// uninterrupted; every other key press advances `draft_version`.
pub fn key_may_edit_draft(key: &nana_ui::KeyInput) -> bool {
    if key.state != KeyState::Pressed || is_modifier(key.physical.0.as_ref()) {
        return false;
    }
    let chord = chord_of(key);
    if chord.types_nothing() {
        return false;
    }
    let key_name = chord.key.as_str();
    let no_ctrl_alt_meta = !chord.ctrl && !chord.alt && !chord.meta;
    if no_ctrl_alt_meta && key_name == "Escape" {
        return false;
    }
    if !chord.alt
        && !chord.meta
        && matches!(
            key_name,
            "ArrowLeft"
                | "ArrowRight"
                | "ArrowUp"
                | "ArrowDown"
                | "Home"
                | "End"
                | "PageUp"
                | "PageDown"
        )
    {
        return false;
    }
    if (chord.ctrl || chord.meta)
        && !chord.alt
        && !chord.shift
        && matches!(key_name, "KeyC" | "KeyA")
    {
        return false;
    }
    true
}

/// `enter_accepts`: plain Enter fills in the open list's row (see
/// [`crate::completion::CompletionView::enter_accepts`]); otherwise it keeps
/// its binding, so a line ending in a bare `/word` sends as typed.
pub fn input_key(
    key: &nana_ui::KeyInput,
    completing: bool,
    enter_accepts: bool,
    keys: &InputKeys,
) -> Option<(Msg, bool)> {
    if completing {
        match completion_key(key) {
            Some(Msg::Editor(EditorMsg::Complete(crate::msg::Complete::Accept(None))))
                if !enter_accepts && chord_of(key) == Hotkey::bare("Enter") => {}
            Some(message) => return Some((message, true)),
            None => {}
        }
    }
    input_shortcut(key, keys).map(|m| (m, true))
}

fn normalize_named_key(name: &str) -> &str {
    match name {
        "LaunchApplication1" => "LaunchApp1",
        "LaunchApplication2" => "LaunchApp2",
        "LaunchMediaPlayer" => "MediaSelect",
        other => other,
    }
}

/// A key press as a chord (layout-resolved for local input shortcuts).
pub(super) fn chord_of(key: &nana_ui::KeyInput) -> Hotkey {
    let m = key.modifiers;
    let logical = key.logical.0.as_ref();
    let mut chars = logical.chars();
    let name = match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
        (Some(c), None) if c.is_ascii_digit() => format!("Digit{c}"),
        (Some(' '), None) => "Space".to_owned(),
        (Some(_), Some(_)) if logical != "Unidentified" => normalize_named_key(logical).to_owned(),
        _ => key.physical.0.as_ref().to_owned(),
    };
    Hotkey {
        ctrl: m.control,
        shift: m.shift,
        alt: m.alt,
        meta: m.meta,
        key: name,
    }
}

/// A key press as a physical-key chord for global hotkey recording, falling back
/// to the normalized logical key name if the physical code is unidentified.
pub(super) fn global_chord_of(key: &nana_ui::KeyInput) -> Hotkey {
    let m = key.modifiers;
    let physical = key.physical.0.as_ref();
    let name = if physical.is_empty() || physical == "Unidentified" {
        let logical = key.logical.0.as_ref();
        let mut chars = logical.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
            (Some(c), None) if c.is_ascii_digit() => format!("Digit{c}"),
            (Some(' '), None) => "Space".to_owned(),
            (Some(_), Some(_)) if logical != "Unidentified" => {
                normalize_named_key(logical).to_owned()
            }
            _ => physical.to_owned(),
        }
    } else {
        physical.to_owned()
    };
    Hotkey {
        ctrl: m.control,
        shift: m.shift,
        alt: m.alt,
        meta: m.meta,
        key: name,
    }
}

fn editor_breaks_line(chord: &Hotkey) -> bool {
    chord.key == "Enter" && !chord.ctrl && !chord.alt && !chord.meta
}

fn completion_key(key: &nana_ui::KeyInput) -> Option<Msg> {
    use crate::msg::Complete;
    let m = key.modifiers;
    if key.state != KeyState::Pressed || m.control || m.alt || m.meta {
        return None;
    }
    let action = match (chord_of(key).key.as_str(), m.shift) {
        ("Tab", false) | ("Enter", false) => Complete::Accept(None),
        ("Tab", true) | ("ArrowUp", false) => Complete::Move(-1),
        ("ArrowDown", false) => Complete::Move(1),
        ("Escape", false) => Complete::Dismiss,
        _ => return None,
    };
    Some(Msg::Editor(EditorMsg::Complete(action)))
}

pub(super) fn input_shortcut(key: &nana_ui::KeyInput, keys: &InputKeys) -> Option<Msg> {
    let chord = chord_of(key);
    let pressed = key.state == KeyState::Pressed
        || (cfg!(windows) && key.state == KeyState::Released && chord.key == "PrintScreen");
    if !pressed {
        return None;
    }
    match keys.matching(&chord) {
        Some(InputKey::Newline) if editor_breaks_line(&chord) => None,
        Some(action) => Some(input_message(action)),
        None => None,
    }
}

/// Click for a key pressed or IME composition committed in the input window.
pub(super) fn keystroke_sound(
    app: &mut App,
    payload: &InputPayload,
    last_keystroke: &mut Option<(Instant, bool)>,
) {
    if !app.settings.sound.keystroke {
        return;
    }
    let now = Instant::now();
    let recent = |any: bool| {
        last_keystroke.is_some_and(|(at, key)| (any || !key) && now - at < KEYSTROKE_DEDUP)
    };
    let key = match payload {
        InputPayload::Key(key) => {
            if key.state != KeyState::Pressed
                || key.repeat
                || is_modifier(key.physical.0.as_ref())
                || recent(false)
            {
                return;
            }
            *last_keystroke = Some((now, true));
            Keystroke::of(key.logical.0.as_ref())
        }
        InputPayload::Composition(
            nana_ui_platform::CompositionInput::Update { .. }
            | nana_ui_platform::CompositionInput::Commit(_),
        ) => {
            if recent(true) {
                return;
            }
            *last_keystroke = Some((now, false));
            Keystroke::Normal
        }
        _ => return,
    };
    app.keystroke(key);
}

/// Process Esc-to-clear-search, hotkey recorder capture, and global hide-input
/// outside the editor. Returns `Some(needs_finish)` when consumed.
pub(super) fn handle_window_key(
    app: &mut App,
    id: WindowId,
    handled: bool,
    payload: &InputPayload,
) -> Option<bool> {
    let InputPayload::Key(key) = payload else {
        return Some(false);
    };
    let is_print_screen_release = key.state == KeyState::Released
        && (key.physical.0.as_ref() == "PrintScreen" || key.logical.0.as_ref() == "PrintScreen");
    if key.state == KeyState::Pressed && chord_of(key) == Hotkey::bare("Escape") {
        match AppWindow::from_fixed_id(id) {
            Some(AppWindow::Overlay(OverlayId::History))
                if app.ui.history.search.with_untracked(Option::is_some) =>
            {
                app.ui.history.search.set(None);
                return Some(true);
            }
            Some(AppWindow::Overlay(OverlayId::Danmaku))
                if app.ui.danmaku.search.with_untracked(Option::is_some) =>
            {
                app.ui.danmaku.search.set(None);
                return Some(true);
            }
            Some(AppWindow::TrayHint) => {
                app.dismiss_tray_hint();
                return Some(true);
            }
            Some(AppWindow::Script) if app.ui.input.script_form.with_untracked(Option::is_some) => {
                app.update(Msg::Script(crate::msg::ScriptMsg::CancelImport));
                return Some(true);
            }
            Some(AppWindow::Input) if !handled => {
                if let Some(layer) = dismiss_input_layer(app.ui) {
                    match layer {
                        DismissedLayer::ClosePrompt => {
                            app.ui.input.close_prompt_open.set(false);
                        }
                        DismissedLayer::Popup => {
                            app.set_input_popup(InputPopupPanel::None);
                        }
                        DismissedLayer::ScriptForm => {
                            app.update(Msg::Script(crate::msg::ScriptMsg::CancelImport));
                        }
                    }
                    return Some(true);
                }
            }
            _ => {}
        }
    }
    if recording_allows_window(id)
        && (key.state == KeyState::Pressed || is_print_screen_release)
        && let Some(target) = app.ui.settings_ui.recording.get_untracked()
    {
        let code = key.physical.0.as_ref();
        let m = key.modifiers;
        if code == "Escape" && !m.control && !m.shift && !m.alt && !m.meta {
            app.update(Msg::RecordHotkey(None));
            return Some(true);
        }
        if !is_modifier(code) {
            let hotkey = match target {
                Shortcut::Global(_) => global_chord_of(key),
                Shortcut::Input(_) => chord_of(key),
            };
            if let Some(refusal) = target.refusal(&hotkey) {
                let text = app.ui.now_t(target.refusal_key(refusal));
                app.notice(text, true);
                return Some(true);
            }
            app.update(Msg::HotkeyCaptured(hotkey));
            return Some(true);
        }
    }
    if id == AppWindow::QUICK_ID
        && !handled
        && let Some(message) = quick_key(key).or_else(|| quick_send_key(key, app.ui))
    {
        app.update(message);
        return Some(true);
    }
    if id == AppWindow::INPUT_ID
        && !handled
        && (key.state == KeyState::Pressed || (cfg!(windows) && is_print_screen_release))
        && app.settings.hotkeys.input.hide.as_ref() == Some(&chord_of(key))
    {
        app.update(Msg::Window(WindowMsg::HideInput));
        return Some(true);
    }
    Some(false)
}

/// Only the Settings window captures key chords for hotkey binding.
fn recording_allows_window(id: WindowId) -> bool {
    id == AppWindow::SETTINGS_ID
}

#[cfg(test)]
mod tests {
    use super::{AppWindow, DismissedLayer, dismiss_input_layer};
    use crate::i18n::Locale;
    use crate::ui::{InputPopupPanel, Ui};
    use nanatype_settings::Settings;
    use std::sync::Arc;

    #[test]
    fn esc_dismisses_close_prompt_then_input_popup() {
        let mut settings = Settings::default();
        settings.general.onboarding_done = true;
        let ui = Ui::new(
            Arc::new(settings),
            Arc::new(nanatype_skin::PreparedSkin::default()),
            Locale::ZhCn,
        );
        ui.input.close_prompt_open.set(true);
        ui.input.popup.set(InputPopupPanel::Output);

        assert!(matches!(
            dismiss_input_layer(ui),
            Some(DismissedLayer::ClosePrompt)
        ));
        ui.input.close_prompt_open.set(false);
        assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Output);

        assert!(matches!(
            dismiss_input_layer(ui),
            Some(DismissedLayer::Popup)
        ));
        ui.input.popup.set(InputPopupPanel::None);

        assert!(dismiss_input_layer(ui).is_none());
    }

    #[test]
    fn hotkey_recorder_ignores_non_settings_windows() {
        assert!(super::recording_allows_window(AppWindow::SETTINGS_ID));
        assert!(!super::recording_allows_window(AppWindow::INPUT_ID));
        assert!(!super::recording_allows_window(AppWindow::DISPLAY_ID));
        assert!(!super::recording_allows_window(AppWindow::SCRIPT_ID));
    }

    #[test]
    fn chord_normalization_handles_named_and_unidentified_function_keys() {
        use nana_ui_platform::{InputModifiers, KeyInput, KeyState};
        let plain = InputModifiers::default();

        let app1 = KeyInput::named(
            "Unidentified",
            "LaunchApplication1",
            KeyState::Pressed,
            plain,
        );
        assert_eq!(
            super::chord_of(&app1),
            nanatype_settings::Hotkey::bare("LaunchApp1")
        );
        assert_eq!(
            super::global_chord_of(&app1),
            nanatype_settings::Hotkey::bare("LaunchApp1")
        );

        let media = KeyInput::named("MediaSelect", "LaunchMediaPlayer", KeyState::Pressed, plain);
        assert_eq!(
            super::chord_of(&media),
            nanatype_settings::Hotkey::bare("MediaSelect")
        );
        assert_eq!(
            super::global_chord_of(&media),
            nanatype_settings::Hotkey::bare("MediaSelect")
        );

        let f13 = KeyInput::named("F13", "F13", KeyState::Pressed, plain);
        assert!(!super::key_may_edit_draft(&f13));
        assert!(!super::key_may_edit_draft(&KeyInput::named(
            "Insert",
            "Insert",
            KeyState::Pressed,
            plain
        )));
    }

    #[cfg(windows)]
    #[test]
    fn print_screen_release_triggers_input_shortcut() {
        use nana_ui_platform::{InputModifiers, KeyInput, KeyState};
        let keys = nanatype_settings::InputKeys {
            hide: Some(nanatype_settings::Hotkey::bare("PrintScreen")),
            ..Default::default()
        };
        let released = KeyInput::named(
            "PrintScreen",
            "PrintScreen",
            KeyState::Released,
            InputModifiers::default(),
        );
        assert!(matches!(
            super::input_shortcut(&released, &keys),
            Some(crate::msg::Msg::Window(crate::msg::WindowMsg::HideInput))
        ));
    }

    #[test]
    fn toggle_popup_and_ui_shortcuts_do_not_mutate_draft() {
        use crate::msg::{ChatMsg, Msg, ScriptMsg, WindowMsg};
        assert!(!super::msg_mutates_draft(&Msg::Window(
            WindowMsg::ToggleInputPopup(InputPopupPanel::Phrases)
        )));
        assert!(!super::msg_mutates_draft(&Msg::Window(
            WindowMsg::ToggleInputPopup(InputPopupPanel::Stickers)
        )));
        assert!(!super::msg_mutates_draft(&Msg::Chat(ChatMsg::Toggle)));
        assert!(!super::msg_mutates_draft(&Msg::Chat(ChatMsg::ClearReply)));
        assert!(!super::msg_mutates_draft(&Msg::Script(ScriptMsg::Back)));
        assert!(!super::msg_mutates_draft(&Msg::Script(ScriptMsg::Skip)));
        assert!(super::msg_mutates_draft(&Msg::Core(
            nanatype_core::Cmd::Send
        )));
    }
}
