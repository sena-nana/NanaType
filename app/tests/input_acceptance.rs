//! Windowless acceptance of the production view, routing and host handoff.
mod common;

use nana_ui::runtime::{DocumentId, Entity, RuntimeDocument};
use nana_ui::runtime::{HeadlessInput, RichEditCommand, RichTextEditor, TextEditAction};
use nana_ui::{NanaTextShaper, runtime::LayoutBox};
use nana_ui_devtools::agent::RuntimeAgentSession;
use nana_ui_platform::{
    CompositionInput, InputModifiers, InputPayload, KeyInput, KeyState, PointerInput, PointerPhase,
    WheelInput, WheelUnit,
};
use nanatype::assets::base64;
use nanatype::host::test_support::{
    fence_speech_composition, input_key, key_may_edit_draft, mount_editor_menu, sync_editor,
};
use nanatype::msg::{EditorMsg, HostMsg, Msg, SpeechMsg, Tool, WindowMsg};
use nanatype::ui::input;
use nanatype_core::Cmd;
use nanatype_settings::{Hotkey, InputKeys};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

const CTRL: InputModifiers = InputModifiers {
    control: true,
    shift: false,
    alt: false,
    meta: false,
};

// Rich clipboard payloads are process-wide, like the OS pasteboard. Fixtures
// each have a private HeadlessHostServices clipboard, so they must not race
// another fixture's copy/cut/paste sequence against that shared payload.
static EDITOR_CLIPBOARD: Mutex<()> = Mutex::new(());

struct Fixture {
    _clipboard: std::sync::MutexGuard<'static, ()>,
    ui: nanatype::ui::Ui,
    session: RuntimeAgentSession,
    editor: Entity<RichTextEditor>,
    input: HeadlessInput,
    shaper: NanaTextShaper,
    messages: Arc<Mutex<Vec<Msg>>>,
    pending: Vec<Msg>,
    edits: usize,
}

fn test_keys(ctrl_enter: bool) -> InputKeys {
    let mut keys = InputKeys::default();
    if ctrl_enter {
        keys.send = Some(Hotkey::ctrl("Enter"));
    }
    keys
}

impl Fixture {
    fn new(ctrl_enter: bool, text: &str) -> Self {
        let clipboard = EDITOR_CLIPBOARD
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let skin = common::skin("nanatype.halo");
        let settings = common::compact_settings();
        let ui = nanatype::ui::Ui::new(Arc::new(settings), skin, nanatype::i18n::Locale::ZhCn);
        ui.editor
            .draft
            .set(Arc::new(nanatype_model::Document::plain(text)));
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
            .unwrap();
        let (_, (editor, _)) = doc
            .context_mut()
            .mount_view_root(id, move || input::input_window(ui))
            .unwrap();
        let messages = Arc::new(Mutex::new(Vec::new()));
        let observed = messages.clone();
        // Same classifier and pre-editor callback phase as Host::mount.
        let keys = test_keys(ctrl_enter);
        let policy = move |key: &KeyInput| {
            let (completing, enter_accepts) = ui.input.completion.with_untracked(|c| {
                c.as_ref()
                    .map_or((false, false), |c| (true, c.enter_accepts()))
            });
            let action = input_key(key, completing, enter_accepts, &keys);
            let mutates = match &action {
                Some((msg, _)) => !matches!(
                    msg,
                    Msg::Editor(EditorMsg::Complete(_))
                        | Msg::Chat(nanatype::msg::ChatMsg::Select(_))
                ),
                None => key_may_edit_draft(key),
            };
            if mutates {
                ui.input.draft_fence.with_untracked(|f| f.bump_version());
                if ui.media.speech.with_untracked(|s| s.phase.active()) {
                    observed.lock().unwrap().push(Msg::Speech(SpeechMsg::Edit));
                }
            }
            match action {
                Some((msg, consumed)) => {
                    observed.lock().unwrap().push(msg);
                    consumed
                }
                None => false,
            }
        };
        doc.context_mut().on_key(editor, policy).unwrap();
        let mut session = RuntimeAgentSession::new(doc, 796, 480).unwrap();
        let input = HeadlessInput::bind(session.document_mut().context_mut(), id);
        Self {
            _clipboard: clipboard,
            ui,
            session,
            editor,
            input,
            shaper: NanaTextShaper::default(),
            messages,
            pending: Vec::new(),
            edits: 0,
        }
    }
    fn id(&self) -> DocumentId {
        self.session.document().document()
    }
    fn node(&self) -> nana_ui::runtime::StableNodeId {
        self.editor.stable_id()
    }
    fn bounds(&self) -> LayoutBox {
        self.session
            .document()
            .context()
            .world()
            .layout_box(self.node())
            .unwrap()
    }
    fn offset(&self) -> f32 {
        self.session
            .document()
            .context()
            .world()
            .scroll_offset(self.node())
            .unwrap()
            .y
    }
    fn visible_bounds(&self) -> LayoutBox {
        let b = self.bounds();
        let world = self.session.document().context().world();
        let (x, y) = world
            .layout_pointer_position(self.node(), b.x, b.y)
            .unwrap();
        let (right, bottom) = world
            .layout_pointer_position(self.node(), b.x + b.width, b.y + b.height)
            .unwrap();
        LayoutBox {
            x,
            y,
            width: right - x,
            height: bottom - y,
        }
    }
    fn selection(&self) -> (usize, usize) {
        let cx = self.session.document().context();
        cx.read(self.editor, |e| e.selection()).unwrap()
    }
    fn text(&self) -> String {
        let cx = self.session.document().context();
        cx.read(self.editor, |e| e.value.text().to_owned()).unwrap()
    }
    fn event(&mut self, payload: InputPayload) {
        let doc = self.session.document();
        let focused = doc.context().world().focused(doc.document()) == Some(self.node());
        if fence_speech_composition(self.ui, &payload, focused) {
            self.pending.push(Msg::Speech(SpeechMsg::Edit));
        }
        self.input.advance(Duration::from_millis(16));
        self.input
            .route_shaped(
                self.session.document_mut().context_mut(),
                payload,
                Some(&mut self.shaper),
            )
            .unwrap();
        let doc = self.session.document();
        input::sync_composing(self.ui, doc.context(), doc.document());
        self.pump();
        self.session.flush().unwrap();
    }
    fn pump(&mut self) {
        for message in common::take_msgs(&mut self.session) {
            match message {
                Msg::Editor(EditorMsg::Changed(rich)) => {
                    nanatype::app::sync_rich_draft(self.ui, rich);
                    self.edits += 1;
                }
                Msg::Window(WindowMsg::SetInputPopup(panel)) => {
                    self.ui.input.popup.set_if_changed(panel);
                    self.pending
                        .push(Msg::Window(WindowMsg::SetInputPopup(panel)));
                }
                message => self.pending.push(message),
            }
        }
    }
    fn key(&mut self, name: &'static str, modifiers: InputModifiers) {
        self.event(InputPayload::Key(KeyInput::named(
            "Unidentified",
            name,
            KeyState::Pressed,
            modifiers,
        )));
    }
    fn pointer(&mut self, phase: PointerPhase, x: f32, y: f32) {
        self.event(InputPayload::Pointer(PointerInput::mouse(phase, x, y)));
    }
    fn click(&mut self, x: f32, y: f32) {
        self.pointer(PointerPhase::Down, x, y);
        self.pointer(PointerPhase::Up, x, y);
    }
    /// Run animations `ms` on, as frames would.
    fn settle(&mut self, ms: u64) {
        self.input.advance(Duration::from_millis(ms));
        self.session
            .document_mut()
            .context_mut()
            .advance_animations(self.input.now());
        self.session.flush().unwrap();
    }
    fn wheel(&mut self, delta: f32) {
        let b = self.visible_bounds();
        self.wheel_at(b.x + b.width / 2.0, b.y + b.height / 2.0, delta);
    }
    fn wheel_at(&mut self, x: f32, y: f32, delta: f32) {
        self.event(InputPayload::Wheel(WheelInput {
            pointer_id: nana_ui_platform::PointerId(0),
            x,
            y,
            delta_x: 0.0,
            delta_y: delta,
            unit: WheelUnit::Pixels,
            modifiers: Default::default(),
        }));
    }
    fn sync(&mut self, focus: bool, commands: Vec<RichEditCommand>) {
        sync_editor(
            self.session.document_mut(),
            self.ui,
            self.editor,
            commands.into_iter().map(Into::into).collect(),
            focus,
        );
        self.pump();
        self.session.flush().unwrap();
    }
    fn focus(&mut self) {
        self.sync(true, Vec::new());
    }
    fn insert_phrase(&mut self, markup: &str) {
        let look =
            nanatype::ui::dialogue::Base::editor(&self.ui.display.skin.get_untracked()).look();
        let fragment = nanatype::ui::rich::to_rich(
            &nanatype_markup::parse(markup).doc,
            &nanatype::ui::rich::Env {
                look: &look,
                urls: &self.ui.display.asset_urls.get_untracked(),
                editor: true,
                locale: self.ui.chrome.locale.get_untracked(),
            },
        );
        sync_editor(
            self.session.document_mut(),
            self.ui,
            self.editor,
            vec![nanatype::app::EditorCommand::Insert(fragment)],
            true,
        );
        self.pump();
        self.session.flush().unwrap();
    }
    fn action(&mut self, action: TextEditAction) {
        let id = self.id();
        let node = self.node();
        assert!(
            self.session
                .document_mut()
                .context_mut()
                .edit_text_action(id, node, action, self.input.services_mut())
                .unwrap(),
            "{action:?}"
        );
        self.pump();
        self.session.flush().unwrap();
    }
}

#[test]
fn rich_phrases_insert_at_the_caret_or_selection_as_one_undo_step() {
    let phrase = "[b]加粗[/b][ruby=かな]字[/ruby][pause][sticker=cats/hello]";
    for selection in [3..3, 3..6] {
        let mut f = Fixture::new(false, "甲乙丙");
        f.focus();
        f.sync(true, vec![RichEditCommand::Select(selection.clone())]);
        let edits = f.edits;
        f.insert_phrase(phrase);
        let suffix = if selection.is_empty() {
            "乙丙"
        } else {
            "丙"
        };
        let expected = nanatype_markup::parse(&format!("甲{phrase}{suffix}")).doc;
        assert_eq!(*f.ui.editor.draft.get_untracked(), expected);
        assert_eq!(
            f.edits,
            edits + 1,
            "no unstyled intermediate reaches the core"
        );
        let caret = f.selection();
        assert_eq!(caret.0, caret.1);
        assert!(caret.0 < f.text().len(), "caret stays before the suffix");
        f.action(TextEditAction::Undo);
        assert_eq!(f.text(), "甲乙丙");
        assert_eq!(f.selection(), (selection.start, selection.end));
        f.action(TextEditAction::Redo);
        assert_eq!(*f.ui.editor.draft.get_untracked(), expected);
        assert_eq!(f.selection(), caret);
    }
}

#[test]
fn same_text_phrases_replace_formatting_and_rich_edits_keep_document_valid() {
    let mut f = Fixture::new(false, "word");
    f.focus();
    f.sync(true, vec![RichEditCommand::SelectAll]);
    f.insert_phrase("[b]word[/b]");
    let expected = nanatype_markup::parse("[b]word[/b]").doc;
    assert_eq!(*f.ui.editor.draft.get_untracked(), expected);
    f.action(TextEditAction::Undo);
    assert_eq!(
        *f.ui.editor.draft.get_untracked(),
        nanatype_model::Document::plain("word")
    );
    f.action(TextEditAction::Redo);
    assert_eq!(*f.ui.editor.draft.get_untracked(), expected);
}

#[test]
fn recheck_phrase_then_typing_undo_redo_keep_the_document() {
    let mut f = Fixture::new(false, "甲👩‍💻乙");
    f.focus();
    f.sync(true, vec![RichEditCommand::Select(3..3)]);
    f.insert_phrase("[b]你好[/b]\n[ruby=かな]字[/ruby][pause][sticker=cats/hello]");
    let inserted = f.ui.editor.draft.get_untracked();
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "继续",
    )));
    let typed = f.ui.editor.draft.get_untracked();
    assert_ne!(typed, inserted);
    f.action(TextEditAction::Undo);
    assert_eq!(f.ui.editor.draft.get_untracked(), inserted);
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "甲👩‍💻乙");
    f.action(TextEditAction::Redo);
    assert_eq!(f.ui.editor.draft.get_untracked(), inserted);
    f.action(TextEditAction::Redo);
    assert_eq!(f.ui.editor.draft.get_untracked(), typed);
    assert!(!f.ui.editor.transaction.get_untracked());
}

#[test]
fn recheck_repeated_phrases_replace_selected_objects_without_duplicate_edits() {
    let mut f = Fixture::new(false, "左右");
    f.focus();
    f.sync(true, vec![RichEditCommand::Select(3..3)]);
    f.insert_phrase("[sticker=cats/hello][pause]");
    let first = f.ui.editor.draft.get_untracked();
    f.insert_phrase("[sticker=cats/hello][pause]");
    let second = f.ui.editor.draft.get_untracked();
    let objects = f
        .session
        .document()
        .context()
        .read(f.editor, |e| e.value.objects().len())
        .unwrap();
    assert_eq!(objects, 4);
    f.action(TextEditAction::Undo);
    assert_eq!(f.ui.editor.draft.get_untracked(), first);
    f.action(TextEditAction::Redo);
    assert_eq!(f.ui.editor.draft.get_untracked(), second);
    f.sync(
        true,
        vec![RichEditCommand::Select(3..3 + 2 * '\u{fffc}'.len_utf8())],
    );
    let edits = f.edits;
    f.insert_phrase("[i]替换[/i]");
    assert_eq!(f.edits, edits + 1);
    assert_eq!(
        *f.ui.editor.draft.get_untracked(),
        nanatype_markup::parse("左[i]替换[/i][sticker=cats/hello][pause]右").doc
    );
    f.action(TextEditAction::Undo);
    assert_eq!(f.ui.editor.draft.get_untracked(), second);
}

#[test]
fn empty_draft_hint_never_overlaps_ime_preedit() {
    let mut f = Fixture::new(false, "");
    let hint_visible = |f: &Fixture| {
        f.session.accessibility_dump().iter().any(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("/input-empty-hint"))
        })
    };
    assert!(hint_visible(&f));
    f.focus();
    assert!(
        hint_visible(&f),
        "a focused empty draft still shows the hint"
    );
    f.event(InputPayload::Composition(CompositionInput::Start));
    f.event(InputPayload::Composition(CompositionInput::Update {
        text: "nihao".into(),
        selection: None,
    }));
    assert!(
        f.ui.editor.draft.get_untracked().is_blank(),
        "preedit is not yet committed"
    );
    assert!(f.session.document().context().editor_composing(f.id()));
    assert!(!hint_visible(&f), "the hint must not paint beneath preedit");
    f.event(InputPayload::Composition(CompositionInput::Commit(
        "你好".into(),
    )));
    assert_eq!(f.text(), "你好");
    assert!(!hint_visible(&f));
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "");
    assert!(hint_visible(&f), "the hint returns once the draft is empty");
}

#[test]
fn real_input_routes_send_settings_and_ime_before_application_shortcuts() {
    for ctrl_enter in [false, true] {
        let mut f = Fixture::new(ctrl_enter, "abc\n中文👩‍💻");
        f.focus();
        f.key("End", CTRL);
        let before = f.text();
        let selection = f.selection();
        for composition in [
            CompositionInput::Start,
            CompositionInput::Update {
                text: "nihao".into(),
                selection: None,
            },
        ] {
            f.event(InputPayload::Composition(composition));
        }
        assert!(f.session.document().context().editor_composing(f.id()));
        for name in [
            "Enter",
            "Escape",
            "ArrowUp",
            "ArrowDown",
            "ArrowLeft",
            "ArrowRight",
        ] {
            for modifiers in [InputModifiers::default(), CTRL] {
                f.key(name, modifiers);
            }
        }
        assert!(
            f.messages.lock().unwrap().is_empty(),
            "IME key leaked to application"
        );
        assert_eq!(f.text(), before);
        assert_eq!(f.selection(), selection);
        f.event(InputPayload::Composition(CompositionInput::Commit(
            "你好".into(),
        )));
        assert_eq!(f.text(), format!("{before}你好"));
        assert!(!f.session.document().context().editor_composing(f.id()));
        f.key("Enter", if ctrl_enter { CTRL } else { Default::default() });
        assert!(matches!(
            f.messages.lock().unwrap().pop(),
            Some(Msg::Core(Cmd::Send))
        ));
        let sent = f.text();
        f.key(
            "Enter",
            InputModifiers {
                shift: true,
                ..Default::default()
            },
        );
        assert_eq!(f.text(), format!("{sent}\n"));
        for name in ["ArrowUp", "ArrowDown"] {
            f.key(
                name,
                InputModifiers {
                    shift: true,
                    ..CTRL
                },
            );
            assert!(
                f.messages.lock().unwrap().is_empty(),
                "selection recalled history"
            );
        }
        f.key("ArrowUp", CTRL);
        assert!(matches!(
            f.messages.lock().unwrap().pop(),
            Some(Msg::Core(Cmd::Recall(-1)))
        ));
        f.key("b", CTRL);
        assert!(matches!(
            f.messages.lock().unwrap().pop(),
            Some(Msg::Editor(EditorMsg::Tool(Tool::Bold)))
        ));
        f.key("Escape", Default::default());
        assert!(matches!(
            f.messages.lock().unwrap().pop(),
            Some(Msg::Window(WindowMsg::HideInput))
        ));
    }
}

#[test]
fn unfocused_wheel_boundaries_hit_testing_caret_follow_and_edge_drag_use_one_viewport() {
    let original = "hello 中文 👩‍💻 e\u{301}\n".repeat(100);
    let mut f = Fixture::new(false, &original);
    assert_eq!(f.session.document().context().world().focused(f.id()), None);
    let selection = f.selection();
    f.wheel(-80.0);
    assert!(f.offset() > 0.0, "hover without focus must scroll");
    assert_eq!(f.selection(), selection);
    f.wheel(-1_000_000.0);
    let bottom = f.offset();
    f.wheel(-1_000_000.0);
    assert_eq!(f.offset(), bottom);
    f.wheel(1_000_000.0);
    assert_eq!(f.offset(), 0.0);
    f.wheel(-200.0);
    let b = f.visible_bounds();
    f.click(b.x + 15.0, b.y + 20.0);
    assert!(f.selection().1 > 0, "click must account for scroll");
    f.key("End", CTRL);
    let bottom = f.offset();
    f.wheel(80.0);
    let read = f.offset();
    assert!(read < bottom);
    f.session.flush().unwrap();
    assert_eq!(f.offset(), read);
    f.key("ArrowLeft", Default::default());
    assert!(f.offset() > read, "navigation must resume caret following");
    f.event(InputPayload::Composition(CompositionInput::Start));
    f.event(InputPayload::Composition(CompositionInput::Update {
        text: "ni".into(),
        selection: None,
    }));
    let caret = f
        .input
        .services()
        .text_input()
        .and_then(|c| c.cursor_area)
        .expect("scrolled IME caret");
    assert!(
        caret.y >= b.y - 1.0 && caret.y <= b.y + b.height + 1.0,
        "caret={caret:?}, bounds={b:?}"
    );
    f.event(InputPayload::Composition(CompositionInput::End));
    f.key("Home", CTRL);
    f.key(
        "PageDown",
        InputModifiers {
            shift: true,
            ..Default::default()
        },
    );
    let (anchor, focus) = f.selection();
    assert_eq!(anchor, 0);
    assert!(focus > 0);
    f.key(
        "PageUp",
        InputModifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(f.selection().0, 0);
    f.key("Home", CTRL);
    f.pointer(PointerPhase::Down, b.x + 15.0, b.y + 20.0);
    f.pointer(PointerPhase::Move, b.x + 20.0, b.y + b.height + 80.0);
    let scroll = f.offset();
    for _ in 0..5 {
        f.settle(20);
    }
    assert!(
        f.offset() > scroll,
        "stationary drag must continue scrolling: before={scroll}, after={}, selection={:?}",
        f.offset(),
        f.selection()
    );
    f.pointer(PointerPhase::Up, b.x + 20.0, b.y + b.height + 80.0);
    assert_eq!(f.text(), original);
    assert_eq!(f.edits, 0);
    assert!(
        f.messages.lock().unwrap().is_empty(),
        "scroll/navigation sent or recalled draft"
    );
    let messages = f
        .session
        .document_mut()
        .context_mut()
        .take_program_messages();
    assert!(messages.iter().all(|m| !matches!(
        m.downcast_ref::<Msg>(),
        Some(Msg::Editor(EditorMsg::Changed(_)) | Msg::Core(Cmd::Send))
    )));
}

#[test]
fn host_handoff_preserves_selection_scroll_and_undo_through_tools_and_refresh() {
    let mut f = Fixture::new(false, "中文👩‍💻\n".repeat(80).as_str());
    f.focus();
    assert_eq!(
        f.session.document().context().world().focused(f.id()),
        Some(f.editor.stable_id())
    );
    let before = f.text();
    f.key("a", CTRL);
    f.sync(
        true,
        vec![RichEditCommand::SetAttrs(
            nana_ui_core::RichSpanStyle::new().weight(700),
        )],
    );
    assert_eq!(
        f.session.document().context().world().focused(f.id()),
        Some(f.editor.stable_id())
    );
    f.action(TextEditAction::Copy);
    f.action(TextEditAction::Cut);
    assert!(f.text().is_empty());
    f.action(TextEditAction::Paste);
    assert_eq!(f.text(), before);
    assert!(
        f.session
            .document()
            .context()
            .read(f.editor, |e| e
                .value
                .spans()
                .iter()
                .any(|(_, s)| s.shape.weight == Some(700)))
            .unwrap()
    );
    let selection = f.selection();
    let offset = f.offset();
    f.ui.display.asset_urls.update(|urls| {
        Arc::make_mut(urls).insert("unused".into(), "unused.png".into());
    });
    f.ui.chrome.chrome_dark.set(true);
    f.ui.display
        .skin
        .set(Arc::new((*f.ui.display.skin.get_untracked()).clone()));
    f.session
        .document_mut()
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(true))
        .unwrap();
    f.session.flush().unwrap();
    assert_eq!(f.selection(), selection);
    assert_eq!(f.offset(), offset);
    f.action(TextEditAction::Undo);
    assert!(f.text().is_empty());
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), before);
}

#[test]
fn compact_workbench_drawers_and_small_windows_preserve_editor() {
    use nana_ui_devtools::agent::AgentSession;
    let mut f = Fixture::new(false, "紧凑工作台");
    f.session.set_viewport(440, 520, 1.0).unwrap();
    f.session.flush().unwrap();
    f.focus();
    f.key("End", CTRL);
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "后",
    )));
    let selection = f.selection();
    for (w, h) in [(440, 520), (360, 380), (1200, 640)] {
        f.session.set_viewport(w, h, 1.0).unwrap();
        f.session.flush().unwrap();
        assert_eq!(f.selection(), selection);
        let b = f.visible_bounds();
        assert!(
            b.width > 0.0 && b.height >= 32.0,
            "editor must remain visible at {w}x{h}: {b:?}"
        );
    }
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "紧凑工作台");
}

#[test]
fn fitted_editor_pointer_and_ime_follow_the_preview_at_the_minimum_width() {
    use nana_ui_devtools::agent::AgentSession;
    for scale in [1.0, 1.5, 2.0] {
        let mut f = Fixture::new(false, "hello world");
        f.session.set_viewport(360, 380, scale).unwrap();
        for _ in 0..4 {
            f.session.flush().unwrap();
        }
        let b = f.visible_bounds();
        assert!(
            b.x >= 8.0 && b.x + b.width <= 352.5,
            "editor must fit within minimum workbench width: {b:?}"
        );
        f.click(b.x + b.width - 2.0, b.y + 4.0);
        assert_eq!(
            f.session.document().context().world().focused(f.id()),
            Some(f.node())
        );
        assert_eq!(
            f.selection(),
            (11, 11),
            "far-right click reaches end of first line"
        );
        f.key("Home", CTRL);
        f.event(InputPayload::Composition(CompositionInput::Start));
        f.event(InputPayload::Composition(CompositionInput::Update {
            text: "nihao".into(),
            selection: None,
        }));
        let caret = f
            .input
            .services()
            .text_input()
            .and_then(|c| c.cursor_area)
            .unwrap();
        assert!(
            caret.x >= b.x - 1.0
                && caret.x <= b.x + b.width + 1.0
                && caret.y >= b.y - 4.0
                && caret.y + caret.height <= b.y + b.height + 4.0,
            "IME follows the composer editor: scale={scale}, {caret:?}, {b:?}"
        );
        f.event(InputPayload::Composition(CompositionInput::Commit(
            "你好".into(),
        )));
        assert_eq!(f.text(), "你好hello world");
        f.action(TextEditAction::Undo);
        assert_eq!(f.text(), "hello world");
    }
}

#[test]
fn resizing_and_drawers_preserve_editor_selection_and_undo_history() {
    use nana_ui_devtools::agent::AgentSession;
    let mut f = Fixture::new(false, "窗口调整前");
    f.focus();
    f.key("End", CTRL);
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "，草稿仍在",
    )));
    let text = f.text();
    let selection = f.selection();
    let editor = f.node();
    for (width, height) in [(360, 380), (440, 520), (1280, 720)] {
        f.session.set_viewport(width, height, 1.0).unwrap();
        f.session.flush().unwrap();
        assert_eq!(f.node(), editor);
        assert_eq!(f.text(), text);
        assert_eq!(f.selection(), selection);
        for (key, expected) in [
            ("input-tb-stickers", nanatype::ui::InputPopupPanel::Stickers),
            ("input-tb-stickers", nanatype::ui::InputPopupPanel::None),
            ("input-tb-phrases", nanatype::ui::InputPopupPanel::Phrases),
            ("input-tb-phrases", nanatype::ui::InputPopupPanel::None),
            ("input-tb-effects", nanatype::ui::InputPopupPanel::Effects),
            ("input-tb-effects", nanatype::ui::InputPopupPanel::None),
        ] {
            let b = f
                .session
                .accessibility_dump()
                .into_iter()
                .find(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(key)))
                .unwrap_or_else(|| panic!("missing {key}"))
                .bounds;
            f.click(b.x + b.width / 2.0, b.y + b.height / 2.0);
            assert_eq!(f.ui.input.popup.get_untracked(), expected);
            assert_eq!(f.node(), editor);
            assert_eq!(f.text(), text);
            assert_eq!(f.selection(), selection);
        }
    }
    let base_skin = f.ui.display.skin.get_untracked();
    for (width, height, font_size) in [(160.0, 96.0, 48.0), (1200.0, 120.0, 16.0)] {
        let mut settings = (*f.ui.chrome.settings.get_untracked()).clone();
        settings.overlays.display.size = Some([width, height]);
        let mut profile = nanatype_settings::SkinPersonalization {
            font_family: Some("Consolas".into()),
            ..Default::default()
        };
        profile
            .surface_mut(nanatype_settings::SURFACE_DISPLAY)
            .text_size = Some(font_size);
        profile
            .surface_mut(nanatype_settings::SURFACE_DISPLAY)
            .line_height = Some(1.8);
        settings
            .skin
            .personalizations
            .insert(settings.skin.id.clone(), profile);
        let skin = nanatype::skin_theme::personalized(&base_skin, &settings, &settings.skin.id);
        f.ui.chrome.settings.set(Arc::new(settings));
        f.ui.display.skin.set(Arc::new(skin));
        f.sync(false, Vec::new());
        assert_eq!(f.node(), editor);
        assert_eq!(f.text(), text);
        assert_eq!(f.selection(), selection);
    }
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "窗口调整前");
    f.action(TextEditAction::Redo);
    assert_eq!(f.text(), text);
}

#[test]
fn secondary_press_mounts_the_production_menu_and_runs_its_selected_edit() {
    let mut f = Fixture::new(false, "右键中文 👩‍💻");
    f.focus();
    f.key("a", CTRL);
    let selection = f.selection();
    let b = f.visible_bounds();
    let mut press = PointerInput::mouse(PointerPhase::Down, b.x + 20.0, b.y + 20.0);
    press.button = 2;
    press.buttons = 2;
    f.event(InputPayload::Pointer(press));
    assert_eq!(f.selection(), selection);
    let (x, y, keyboard) = f
        .pending
        .drain(..)
        .find_map(|m| match m {
            Msg::Host(HostMsg::EditorContext { x, y, keyboard }) => Some((x, y, keyboard)),
            _ => None,
        })
        .expect("actual secondary press must dispatch menu request");
    assert!(!keyboard);
    assert!(x > b.x && y > b.y);
    let node = f.node();
    let overlay = mount_editor_menu(
        f.session.document_mut(),
        f.ui,
        node,
        (790.0, 350.0, true),
        false,
    )
    .unwrap();
    f.session.flush().unwrap();
    let menu_node = f
        .session
        .document()
        .context()
        .world()
        .node(overlay.stable_id())
        .unwrap()
        .children[0];
    let menu = Entity::<nana_ui::runtime::ContextMenu>::from_stable_id(menu_node);
    let disabled = f
        .session
        .document()
        .context()
        .read(menu, |m| {
            m.items.iter().map(|i| i.disabled).collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(disabled, vec![true, true, false, false, true, false]);
    let bounds = f
        .session
        .document()
        .context()
        .world()
        .layout_box(menu_node)
        .unwrap();
    assert!(
        bounds.x >= 0.0
            && bounds.y >= 0.0
            && bounds.x + bounds.width <= 796.5
            && bounds.y + bounds.height <= 480.5
    );
    f.key("Enter", Default::default());
    assert!(matches!(
        f.pending.pop(),
        Some(Msg::Host(HostMsg::EditorAction {
            action: TextEditAction::Cut
        }))
    ));
    assert!(
        f.messages.lock().unwrap().is_empty(),
        "menu Enter must not send draft"
    );
    f.session
        .document_mut()
        .context_mut()
        .remove_view(overlay)
        .unwrap();
    f.action(TextEditAction::Cut);
    assert_eq!(f.input.services().clipboard(), Some("右键中文 👩‍💻"));
    assert!(f.text().is_empty());
    assert_eq!(
        f.session.document().context().world().focused(f.id()),
        Some(node)
    );
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "右键中文 👩‍💻");
    f.action(TextEditAction::Redo);
    assert!(f.text().is_empty());
    f.action(TextEditAction::Paste);
    assert_eq!(f.text(), "右键中文 👩‍💻");
    f.key("Home", CTRL);
    let old = f.selection();
    // Right-click the far edge of the editor inside the composer card.
    let x = b.x + b.width - 20.0;
    let mut press = PointerInput::mouse(PointerPhase::Down, x, b.y + 20.0);
    press.button = 2;
    press.buttons = 2;
    f.event(InputPayload::Pointer(press));
    assert_ne!(
        f.selection(),
        old,
        "without a selection, secondary press must position caret"
    );
}

#[test]
fn unicode_navigation_deletion_multiclick_and_ime_geometry_follow_the_visible_caret() {
    let mut f = Fixture::new(false, "甲👨‍👩‍👧‍👦e\u{301}乙\nabc def");
    f.focus();
    f.key("Home", CTRL);
    f.key("End", Default::default());
    assert_eq!(f.selection().1, "甲👨‍👩‍👧‍👦e\u{301}乙".len());
    f.key("ArrowLeft", Default::default());
    f.key("Backspace", Default::default());
    f.key("Backspace", Default::default());
    assert_eq!(f.text(), "甲乙\nabc def");
    f.key("End", CTRL);
    f.key("ArrowLeft", CTRL);
    assert_eq!(f.selection().1, "甲乙\nabc ".len());
    f.key("End", CTRL);
    f.key("Backspace", CTRL);
    assert_eq!(f.text(), "甲乙\nabc ");
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "甲乙\nabc def");
    f.key("a", CTRL);
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "hello world\n中文👩‍💻",
    )));
    f.key("Home", CTRL);
    let b = f.visible_bounds();
    f.click(b.x + 15.0, b.y + 10.0);
    f.click(b.x + 15.0, b.y + 10.0);
    assert_eq!(f.selection(), (0, 5), "double click selects word");
    f.click(b.x + 15.0, b.y + 10.0);
    let (start, end) = f.selection();
    assert_eq!(start, 0);
    assert_eq!(
        &f.text()[start..end].trim_end_matches('\n'),
        &"hello world",
        "triple click selects paragraph"
    );
    f.key("End", CTRL);
    // HostServices receives the same scrolled logical caret used to paint.
    let caret = f
        .input
        .services()
        .text_input()
        .and_then(|c| c.cursor_area)
        .expect("IME caret geometry");
    assert!(
        caret.x >= b.x - 1.0
            && caret.y >= b.y - 1.0
            && caret.x <= b.x + b.width + 1.0
            && caret.y <= b.y + b.height + 1.0,
        "caret={caret:?} bounds={b:?}"
    );
}

#[cfg(windows)]
#[test]
#[ignore = "explicit acceptance only: temporarily uses the system clipboard and restores it"]
fn windows_system_clipboard_round_trip_and_image_fallback() {
    use nana_ui_platform::HostServices;
    use nanatype::host::test_support::EditorClipboard;
    use windows::Win32::System::{Com::*, Ole::*};
    use windows::core::{GUID, Interface};
    // Materialize formats before touching the clipboard: OleGetClipboard can
    // return a proxy onto its live contents. Never log the saved data.
    struct ClipboardRestore(Option<IDataObject>);
    impl Drop for ClipboardRestore {
        fn drop(&mut self) {
            unsafe {
                OleSetClipboard(self.0.as_ref()).expect("restore original clipboard");
                OleFlushClipboard().expect("persist restored clipboard");
                OleUninitialize();
            }
        }
    }
    unsafe {
        OleInitialize(None).unwrap();
    }
    let original = unsafe { OleGetClipboard().unwrap() };
    let snapshot: IDataObject = unsafe { CreateDataCache(None, &GUID::zeroed()).unwrap() };
    let cache: IOleCache = snapshot.cast().unwrap();
    let formats = unsafe { original.EnumFormatEtc(DATADIR_GET.0 as u32).unwrap() };
    loop {
        let mut format = [FORMATETC::default()];
        let mut fetched = 0;
        unsafe {
            formats.Next(&mut format, Some(&mut fetched)).ok().unwrap();
        }
        if fetched == 0 {
            break;
        }
        let medium = unsafe { original.GetData(&format[0]).unwrap() };
        unsafe {
            cache.Cache(&format[0], 0).unwrap();
            cache.SetData(&format[0], &medium, true).unwrap();
        }
    }
    let _restore = ClipboardRestore(Some(snapshot));
    let mut services = EditorClipboard;
    services.write_clipboard("NanaType 离屏验收 👩‍💻").unwrap();
    assert_eq!(
        services.read_clipboard().unwrap().as_deref(),
        Some("NanaType 离屏验收 👩‍💻")
    );
    let mut f = Fixture::new(false, "");
    f.focus();
    let id = f.id();
    let node = f.node();
    assert!(
        f.session
            .document_mut()
            .context_mut()
            .edit_text_action(id, node, TextEditAction::Paste, &mut services)
            .unwrap()
    );
    f.pump();
    f.session.flush().unwrap();
    assert_eq!(f.text(), "NanaType 离屏验收 👩‍💻");
    f.key("a", CTRL);
    assert!(
        f.session
            .document_mut()
            .context_mut()
            .edit_text_action(id, node, TextEditAction::Cut, &mut services)
            .unwrap()
    );
    f.pump();
    f.session.flush().unwrap();
    assert!(f.text().is_empty());
    assert_eq!(
        services.read_clipboard().unwrap().as_deref(),
        Some("NanaType 离屏验收 👩‍💻")
    );
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "NanaType 离屏验收 👩‍💻");
    arboard::Clipboard::new()
        .unwrap()
        .set_image(arboard::ImageData {
            width: 2,
            height: 1,
            bytes: std::borrow::Cow::Owned(vec![255, 0, 0, 255, 0, 255, 0, 255]),
        })
        .unwrap();
    let mut f = Fixture::new(false, "");
    f.focus();
    let id = f.id();
    let node = f.node();
    f.session
        .document_mut()
        .context_mut()
        .edit_text_action(id, node, TextEditAction::Paste, &mut services)
        .unwrap();
    f.pump();
    assert!(
        f.pending
            .iter()
            .any(|m| matches!(m, Msg::Editor(EditorMsg::Paste))),
        "rich image paste must ask application for the image"
    );
}

#[test]
fn inline_images_and_markers_survive_clipboard_undo_scroll_and_resource_refresh() {
    use nanatype_model::{AssetRef, Atom, AtomKind, Document, Inline, Marker};
    let mut f = Fixture::new(false, "");
    let asset: AssetRef = "blob:acceptance-image".parse().unwrap();
    let mut doc = Document::from_inlines(vec![
        Inline::Atom(Atom {
            kind: AtomKind::Image,
            asset: asset.clone(),
            height_em: 3.0,
            alt: "image".into(),
            effects: Default::default(),
        }),
        Inline::Marker(Marker::Wait { ms: 120 }),
    ]);
    doc.paragraphs
        .extend(Document::plain(&"long image draft 中文 👩‍💻\n".repeat(80)).paragraphs);
    f.ui.editor.draft.set(Arc::new(doc));
    // A generated solid PNG makes image rendering measurable.
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 25, 85, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let data_url = format!("data:image/png;base64,{}", base64(&png));
    f.ui.display.asset_urls.update(|urls| {
        Arc::make_mut(urls).insert(asset.to_string(), data_url);
    });
    f.session.flush().unwrap();
    f.focus();
    f.key("End", CTRL);
    assert!(f.offset() > 0.0);
    let bottom = f.offset();
    f.wheel(80.0);
    assert!(f.offset() < bottom);
    f.key("Home", CTRL);
    let initial = f
        .session
        .document()
        .context()
        .read(f.editor, |e| e.value.clone())
        .unwrap();
    assert_eq!(initial.objects().len(), 2);
    assert!(matches!(
        initial.objects()[0].1.content,
        nana_ui_core::RichObjectContent::Image { .. }
    ));
    f.key("a", CTRL);
    f.action(TextEditAction::Copy);
    f.action(TextEditAction::Cut);
    f.action(TextEditAction::Paste);
    let pasted = f
        .session
        .document()
        .context()
        .read(f.editor, |e| e.value.clone())
        .unwrap();
    assert_eq!(
        pasted, initial,
        "internal paste must preserve formatted objects"
    );
    f.action(TextEditAction::Undo);
    assert!(f.text().is_empty());
    f.action(TextEditAction::Redo);
    f.key("Home", CTRL);
    let selection = f.selection();
    f.ui.display.asset_urls.update(|urls| {
        Arc::make_mut(urls).insert("newly-loaded".into(), "data:,ignored".into());
    });
    f.session.flush().unwrap();
    assert_eq!(f.selection(), selection);
    let out =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/editor-acceptance");
    std::fs::create_dir_all(&out).unwrap();
    f.session
        .screenshot_png(out.join("inline-objects.png"))
        .unwrap();
    let (_, pixels) = f.session.screenshot_rgba().unwrap();
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 245 && p[1] < 35 && p[2] > 75 && p[2] < 95)
            .count()
            > 1000,
        "inline picture pixels must render"
    );
}

#[test]
fn layout_switch_preserves_editor_selection_rich_content_and_undo() {
    let mut f = Fixture::new(false, "甲乙丙");
    f.session.flush().unwrap();
    f.focus();
    f.key("End", CTRL);
    f.insert_phrase("[b]中文[/b][size=1.5]大字[/size][pause][sticker=cats/hello]");
    f.key("a", CTRL);
    let (text, draft, selection) = (f.text(), f.ui.editor.draft.get_untracked(), f.selection());
    let pin_btn = f
        .session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some("input-titlebar-pin"))
        })
        .unwrap();
    assert!(pin_btn.bounds.width > 0.0);
    f.pending.clear();
    f.click(
        pin_btn.bounds.x + pin_btn.bounds.width / 2.0,
        pin_btn.bounds.y + pin_btn.bounds.height / 2.0,
    );
    let edit = f
        .pending
        .drain(..)
        .find_map(|msg| match msg {
            Msg::Settings(msg) => Some(msg),
            _ => None,
        })
        .expect("pin button dispatches a settings edit");
    let mut settings = (*f.ui.chrome.settings.get_untracked()).clone();
    let initial_pin = settings.input.always_on_top;
    let _ = common::apply_test_settings_msg(&mut settings, edit);
    assert_eq!(settings.input.always_on_top, !initial_pin);
    f.ui.chrome.settings.set(Arc::new(settings));
    f.sync(true, Vec::new());
    assert_eq!(f.text(), text);
    assert_eq!(f.ui.editor.draft.get_untracked(), draft);
    assert_eq!(f.selection(), selection);
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "甲乙丙");
    f.action(TextEditAction::Redo);
    assert_eq!(f.text(), text);
    assert_eq!(f.ui.editor.draft.get_untracked(), draft);
}

#[test]
fn typography_popovers_keep_selection_and_dispatch_authored_attributes() {
    use nanatype_model::{FontSlot, ParagraphAlign, Size};
    for (panel, expected_popup, choice, expected) in [
        (
            "tb-size",
            nanatype::ui::InputPopupPanel::Size,
            "tb-apply-pixels",
            Tool::Size(Some(Size::Px(28.0))),
        ),
        (
            "tb-font",
            nanatype::ui::InputPopupPanel::Font,
            "tb-font-accent",
            Tool::Font(Some(FontSlot::Accent)),
        ),
        (
            "tb-align",
            nanatype::ui::InputPopupPanel::Align,
            "tb-align-center",
            Tool::Align(Some(ParagraphAlign::Center)),
        ),
    ] {
        let mut f = Fixture::new(false, "中文\nsecond");
        f.session.flush().unwrap();
        f.sync(true, vec![RichEditCommand::Select(0..6)]);
        let selection = f.selection();
        let before = f.text();
        let label = f.ui.now_t(panel);
        let button = f
            .session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.label.as_deref() == Some(label.as_str()))
            .unwrap()
            .bounds;
        f.click(
            button.x + button.width / 2.0,
            button.y + button.height / 2.0,
        );
        assert_eq!(f.text(), before, "opening {panel} must not change text");
        assert_eq!(
            f.selection(),
            selection,
            "opening {panel} must retain selection"
        );
        assert_eq!(f.ui.input.popup.get_untracked(), expected_popup);
        f.settle(250);

        let label = f.ui.now_t(choice);
        let button = f
            .session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.label.as_deref() == Some(label.as_str()))
            .unwrap_or_else(|| panic!("missing popover choice {label}"))
            .bounds;
        f.click(
            button.x + button.width / 2.0,
            button.y + button.height / 2.0,
        );
        let tool = f
            .pending
            .drain(..)
            .find_map(|m| {
                if let Msg::Editor(EditorMsg::Tool(t)) = m {
                    Some(t)
                } else {
                    None
                }
            })
            .expect("panel choice dispatches a tool");
        if panel == "tb-size" {
            let Tool::Size(Some(Size::Px(px))) = tool else {
                panic!("pixel size command");
            };
            assert!((4.0..=400.0).contains(&px));
        } else {
            assert_eq!(tool, expected);
        }
        assert_eq!(f.selection(), selection);
        assert_eq!(
            f.ui.input.popup.get_untracked(),
            nanatype::ui::InputPopupPanel::None
        );
    }
}

/// An open `@` list as the app publishes it.
fn open_mentions(f: &Fixture) {
    let user = nanatype_model::ChatUser {
        uid: "1".into(),
        name: "Alice".into(),
        avatar: None,
    };
    let items = nanatype::completion::users(
        [(nanatype::chat::Platform::Twitch, &user)].into_iter(),
        "",
        nanatype::i18n::Locale::ZhCn,
    );
    f.ui.input
        .completion
        .set(Some(Arc::new(nanatype::completion::CompletionView {
            trigger: nanatype::completion::Trigger::Mention,
            start: 3,
            first: 0,
            items: items.into(),
            selected: 0,
            chosen: false,
        })));
}

#[test]
fn an_open_completion_list_takes_tab_enter_arrows_and_escape_first() {
    use nanatype::msg::Complete;
    let mut f = Fixture::new(false, "");
    f.focus();
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "hi @",
    )));
    assert_eq!(f.text(), "hi @");
    // The caret reaches the app, which completes from it.
    assert!(
        f.pending
            .iter()
            .any(|m| matches!(m, Msg::Editor(EditorMsg::Selection(s)) if *s == (4..4))),
        "caret not reported"
    );
    let token = nanatype::completion::token(&f.text(), 4).unwrap();
    assert_eq!(token.trigger, nanatype::completion::Trigger::Mention);
    assert_eq!(token.range, 3..4);
    open_mentions(&f);
    f.session.flush().unwrap();
    f.messages.lock().unwrap().clear();
    for (name, shift, expected) in [
        ("Tab", false, Complete::Accept(None)),
        ("Enter", false, Complete::Accept(None)),
        ("ArrowDown", false, Complete::Move(1)),
        ("ArrowUp", false, Complete::Move(-1)),
        ("Tab", true, Complete::Move(-1)),
        ("Escape", false, Complete::Dismiss),
    ] {
        f.key(
            name,
            InputModifiers {
                shift,
                ..Default::default()
            },
        );
        let got = f.messages.lock().unwrap().pop();
        assert!(
            matches!(got, Some(Msg::Editor(EditorMsg::Complete(c))) if c == expected),
            "{name} shift={shift}"
        );
    }
    // None of them reached the editor.
    assert_eq!(f.text(), "hi @");
    // Closed, the keys are the input window's own again.
    f.ui.input.completion.set(None);
    f.key("Escape", Default::default());
    assert!(matches!(
        f.messages.lock().unwrap().pop(),
        Some(Msg::Window(WindowMsg::HideInput))
    ));
}

/// The list as the app opens it for the text before the caret.
fn open_commands(f: &Fixture, caret: usize) -> nanatype::completion::Completion {
    let text = f.text();
    let token = nanatype::completion::token(&text, caret).unwrap();
    let items = nanatype::completion::commands(
        &f.ui.display.skin.get_untracked(),
        Default::default(),
        &token.needle,
        nanatype::i18n::Locale::ZhCn,
    );
    let open = nanatype::completion::Completion {
        token,
        items: items.into(),
        selected: 0,
        first: 0,
        chosen: false,
    };
    let completer = nanatype::completion::Completer {
        open: Some(open.clone()),
        ..Default::default()
    };
    f.ui.input.completion.set(completer.view());
    open
}

/// Saves the input window when `NANATYPE_COMPLETION_CAPTURE` names a folder.
fn capture(f: &mut Fixture, name: &str) {
    if let Ok(dir) = std::env::var("NANATYPE_COMPLETION_CAPTURE") {
        std::fs::create_dir_all(&dir).unwrap();
        f.session
            .screenshot_png(std::path::Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn the_rich_list_hangs_under_the_word_it_completes() {
    let mut f = Fixture::new(false, "");
    f.focus();
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "今天 /",
    )));
    open_commands(&f, f.text().len());
    f.session.flush().unwrap();
    let editor = f.editor.stable_id();
    let place = |f: &Fixture| {
        let anchor = nanatype::ui::input::completion::anchor(
            f.ui,
            f.session.document().context().world(),
            editor,
        )
        .expect("placed");
        anchor.at
    };
    let at = place(&f);
    f.ui.input.completion_at.set(Some(at));
    f.session.flush().unwrap();
    // Laid out with the list: the place settles.
    let settled = nanatype::ui::input::completion::anchor(
        f.ui,
        f.session.document().context().world(),
        editor,
    )
    .unwrap();
    assert!(settled.settled, "{settled:?}");
    let world = f.session.document().context().world();
    let list = world
        .layout_box(f.ui.input.completion_node.get_untracked().unwrap())
        .unwrap();
    assert!(list.height > 0.0, "list not shown");
    // Above the bottom composer card inside the window, past the text before `/`.
    let bounds = world.layout_box(editor).unwrap();
    assert!(
        settled.at[1] >= 0.0 && settled.at[1] + list.height <= bounds.y + 1.0,
        "completion list should open cleanly above bottom editor: settled={settled:?}, list={list:?}, editor={bounds:?}"
    );
    assert!(settled.at[0] > bounds.x, "{settled:?}");
    // Typing on moves it along with the word.
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "wait 800",
    )));
    open_commands(&f, f.text().len());
    f.session.flush().unwrap();
    let further = place(&f);
    assert!(further[0] > at[0], "{further:?} vs {at:?}");
    f.ui.input.completion_at.set(Some(further));
    f.session.flush().unwrap();
    capture(&mut f, "rich");
}

#[test]
fn accepting_replaces_the_token_with_a_mention() {
    // Rich: select the token, then insert the mention as the app does.
    let mut f = Fixture::new(false, "");
    f.focus();
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "hi @Al",
    )));
    let token = nanatype::completion::token(&f.text(), 6).unwrap();
    f.sync(true, vec![RichEditCommand::Select(token.range)]);
    f.insert_phrase("[at=1 name=\"Alice\"] ");
    let draft = f.ui.editor.draft.get_untracked();
    assert!(draft.plain_text().starts_with("hi @Alice"), "{draft:?}");
    assert!(!f.text().contains('@'), "{:?}", f.text());
    assert!(nanatype::completion::token(&f.text(), f.text().len()).is_none());
}

#[test]
fn accepting_an_effect_drops_the_token_and_styles_what_follows() {
    let mut f = Fixture::new(false, "");
    f.focus();
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "hi /wave",
    )));
    let token = nanatype::completion::token(&f.text(), f.text().len()).unwrap();
    // As the app accepts it: select the token, delete it, set the effect.
    let mut effects = nanatype_model::Effects::default();
    effects.switch(nanatype_model::Continuous::new(
        nanatype_model::ContinuousKind::Wave,
    ));
    let wave = nana_ui_core::RichSpanStyle::new().effect(nanatype::ui::rich::attr_index_any(
        &effects,
        nanatype_model::Pace::Inherit,
    ));
    sync_editor(
        f.session.document_mut(),
        f.ui,
        f.editor,
        vec![
            RichEditCommand::Select(token.range).into(),
            nanatype::app::EditorCommand::Delete,
            RichEditCommand::SetAttrs(wave).into(),
        ],
        true,
    );
    f.pump();
    f.session.flush().unwrap();
    assert_eq!(f.text(), "hi ");
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "x",
    )));
    let draft = f.ui.editor.draft.get_untracked();
    let runs: Vec<_> = draft.paragraphs[0]
        .inlines
        .iter()
        .filter_map(|i| match i {
            nanatype_model::Inline::Text(run) => Some((run.text.as_str(), run.effects.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        runs,
        [("hi ", Default::default()), ("x", effects)],
        "{draft:?}"
    );
    // Deleting the token was one undo step of its own.
    f.sync(true, vec![RichEditCommand::Undo]);
    f.sync(true, vec![RichEditCommand::Undo]);
    assert_eq!(f.text(), "hi /wave");
}

#[test]
fn clicking_quick_phrase_card_inserts_into_unfocused_editor() {
    use nanatype_settings::QuickPhrase;
    let mut f = Fixture::new(false, "");
    f.ui.chrome.settings.update(|s| {
        let mut next = (**s).clone();
        next.assets.phrases = vec![
            QuickPhrase {
                label: "问候".into(),
                markup: "大家好！".into(),
                send: false,
                hotkey: None,
            },
            QuickPhrase {
                label: "晚上好".into(),
                markup: String::new(),
                send: false,
                hotkey: None,
            },
            QuickPhrase {
                label: "两行".into(),
                markup: "第一行\r\n第二行".into(),
                send: false,
                hotkey: None,
            },
            QuickPhrase {
                label: "强调".into(),
                markup: "[b]加粗[/b]".into(),
                send: false,
                hotkey: None,
            },
        ];
        *s = Arc::new(next);
    });
    f.session.flush().unwrap();

    let world_focused = |f: &Fixture| {
        let doc = f.session.document();
        doc.context().world().focused(doc.document())
    };
    assert_ne!(
        world_focused(&f),
        Some(f.node()),
        "editor should start unfocused"
    );

    // Click toolbar phrases button -> opens Phrases popover.
    let btn_b = common::keyed(&f.session, "input-tb-phrases").bounds;
    f.click(btn_b.x + btn_b.width / 2.0, btn_b.y + btn_b.height / 2.0);
    f.settle(300);
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::Phrases
    );
    assert!(common::maybe_keyed(&f.session, "input-popup-phrases").is_some());

    // Case (a): normal plain-text phrase card click on an unfocused editor.
    f.pending.clear();
    let card0 = common::keyed(&f.session, "input-dock-phrase-0").bounds;
    f.click(card0.x + card0.width / 2.0, card0.y + card0.height / 2.0);
    f.settle(100);
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::Phrases,
        "phrases popover stays open for multi-insert"
    );
    let dispatched: Vec<usize> = f
        .pending
        .drain(..)
        .filter_map(|m| match m {
            Msg::Editor(EditorMsg::InsertPhrase(i)) => Some(i),
            _ => None,
        })
        .collect();
    assert_eq!(dispatched, vec![0]);

    let phrase0 =
        f.ui.chrome
            .settings
            .with_untracked(|s| s.assets.phrases[0].effective_markup().to_owned());
    f.insert_phrase(&phrase0);
    assert_eq!(f.text(), "大家好！");
    assert_eq!(
        *f.ui.editor.draft.get_untracked(),
        nanatype_model::Document::plain("大家好！")
    );
    assert!(
        common::maybe_keyed(&f.session, "input-empty-hint").is_none(),
        "empty hint hides once phrase is inserted"
    );

    // Case (b): label-only phrase (empty markup) uses `effective_markup()` and inserts on click.
    let card1 = common::keyed(&f.session, "input-dock-phrase-1").bounds;
    f.click(card1.x + card1.width / 2.0, card1.y + card1.height / 2.0);
    f.settle(100);
    assert!(
        f.pending
            .drain(..)
            .any(|m| matches!(m, Msg::Editor(EditorMsg::InsertPhrase(1))))
    );
    let phrase1 =
        f.ui.chrome
            .settings
            .with_untracked(|s| s.assets.phrases[1].effective_markup().to_owned());
    f.insert_phrase(&phrase1);
    assert_eq!(f.text(), "大家好！晚上好");

    // Case (c): CRLF phrase normalizes to `\n` without corrupting selection or length.
    let phrase2 =
        f.ui.chrome
            .settings
            .with_untracked(|s| s.assets.phrases[2].effective_markup().to_owned());
    f.insert_phrase(&phrase2);
    assert_eq!(f.text(), "大家好！晚上好第一行\n第二行");
    assert_eq!(
        *f.ui.editor.draft.get_untracked(),
        nanatype_markup::parse("大家好！晚上好第一行\n第二行").doc
    );

    // Case (d): rich markup phrase inserts styled content.
    let phrase3 =
        f.ui.chrome
            .settings
            .with_untracked(|s| s.assets.phrases[3].effective_markup().to_owned());
    f.insert_phrase(&phrase3);
    assert_eq!(
        *f.ui.editor.draft.get_untracked(),
        nanatype_markup::parse("大家好！晚上好第一行\n第二行[b]加粗[/b]").doc
    );
}

#[test]
fn quick_phrase_completion_triggers_automatically_from_prefix() {
    use nanatype::completion::{self, CompletionView, Insert, Trigger};
    use nanatype::msg::Complete;
    use nanatype_settings::QuickPhrase;

    let phrases = vec![
        QuickPhrase {
            label: "打招呼".into(),
            markup: "[b]你好[/b] {{speaker}}".into(),
            send: false,
            hotkey: None,
        },
        QuickPhrase {
            label: "上屏祝福".into(),
            markup: "祝你好运！".into(),
            send: true,
            hotkey: None,
        },
        QuickPhrase {
            label: "/waiter".into(),
            markup: "服务员你好".into(),
            send: false,
            hotkey: None,
        },
    ];
    let mut f = Fixture::new(false, "");
    f.ui.chrome.speaker.update(|sp| sp.name = "奈奈".into());
    f.focus();

    // Non-prefix substrings and exact plain-text matches do not trigger.
    assert!(
        completion::phrase_matches(&phrases, "好运", "好运".len(), nanatype::i18n::Locale::ZhCn)
            .is_none()
    );
    assert!(
        completion::phrase_matches(
            &phrases,
            "祝你好运！",
            "祝你好运！".len(),
            nanatype::i18n::Locale::ZhCn
        )
        .is_none()
    );

    // `@` and `/` triggers take priority over automatic phrase prefix matching.
    assert_eq!(
        completion::token("/wa", "/wa".len()).unwrap().trigger,
        Trigger::Command
    );
    assert_eq!(
        completion::token("@a", "@a".len()).unwrap().trigger,
        Trigger::Mention
    );

    // Typing the start of a phrase ("今天 打") triggers `Trigger::Phrase` automatically.
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "今天 打",
    )));
    let (token, items) = completion::phrase_matches(
        &phrases,
        &f.text(),
        f.text().len(),
        nanatype::i18n::Locale::ZhCn,
    )
    .unwrap();
    assert_eq!(token.trigger, Trigger::Phrase);
    assert_eq!(token.range, 7..10);
    assert_eq!(token.needle, "打");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].insert, Insert::Phrase(0));
    let items: Arc<[completion::Item]> = items.into();

    f.ui.input.completion.set(Some(Arc::new(CompletionView {
        trigger: token.trigger,
        start: token.range.start,
        first: 0,
        items: Arc::clone(&items),
        selected: 0,
        chosen: false,
    })));
    f.session.flush().unwrap();
    let anchor = nanatype::ui::input::completion::anchor(
        f.ui,
        f.session.document().context().world(),
        f.editor.stable_id(),
    )
    .expect("phrase completion anchor");
    f.ui.input.completion_at.set(Some(anchor.at));
    f.session.flush().unwrap();
    assert!(common::maybe_keyed(&f.session, "input-completion").is_some());

    // Plain Enter without choosing a row does not hijack send; Tab and ArrowDown+Enter accept.
    f.messages.lock().unwrap().clear();
    f.key("Enter", Default::default());
    assert!(matches!(
        f.messages.lock().unwrap().pop(),
        Some(Msg::Core(Cmd::Send))
    ));
    f.key("Tab", Default::default());
    assert!(matches!(
        f.messages.lock().unwrap().pop(),
        Some(Msg::Editor(EditorMsg::Complete(Complete::Accept(None))))
    ));
    f.key("ArrowDown", Default::default());
    assert!(matches!(
        f.messages.lock().unwrap().pop(),
        Some(Msg::Editor(EditorMsg::Complete(Complete::Move(1))))
    ));
    f.ui.input.completion.set(Some(Arc::new(CompletionView {
        trigger: token.trigger,
        start: token.range.start,
        first: 0,
        items,
        selected: 0,
        chosen: true,
    })));
    f.session.flush().unwrap();
    f.key("Enter", Default::default());
    assert!(matches!(
        f.messages.lock().unwrap().pop(),
        Some(Msg::Editor(EditorMsg::Complete(Complete::Accept(None))))
    ));

    // Accepting phrase 0 replaces "打" with expanded markup in one undo step.
    let expanded = nanatype_markup::expand_template(phrases[0].effective_markup(), |k| match k {
        "speaker" | "name" => Some("奈奈".into()),
        _ => None,
    });
    f.ui.input.completion.set(None);
    f.ui.input.completion_at.set(None);
    f.sync(true, vec![RichEditCommand::Select(token.range)]);
    f.insert_phrase(&expanded);
    assert_eq!(
        *f.ui.editor.draft.get_untracked(),
        nanatype_markup::parse("今天 [b]你好[/b] 奈奈").doc
    );
    f.action(TextEditAction::Undo);
    assert_eq!(f.text(), "今天 打");
}

#[test]
fn zz_probe_caret_geometry() {
    let mut f = Fixture::new(false, "");
    f.focus();
    f.event(InputPayload::Text(nana_ui_platform::CommittedText::new(
        "今天 /wa",
    )));
    let world = f.session.document().context().world();
    let id = f.node();
    let lb = world.layout_box(id);
    let pb = world.presentation_input_bounds(id);
    let so = world.scroll_offset(id);
    let tl = world.text_layout(id).map(|(_, l)| {
        let n = f.text().len();
        (
            l.is_vertical(),
            nana_ui::runtime::internal::rich_editor_caret_box(l, n),
            nana_ui::runtime::internal::rich_editor_caret_box(l, 0),
        )
    });
    eprintln!("layout={lb:?} pres={pb:?} scroll={so:?} caret={tl:?}");
}

#[test]
fn speech_edit_classifier_catches_mutations_but_leaves_navigation_and_send_alone() {
    let key =
        |logical, modifiers| KeyInput::named("Unidentified", logical, KeyState::Pressed, modifiers);
    for logical in ["x", "中", "Backspace", "Delete"] {
        assert!(
            key_may_edit_draft(&key(logical, Default::default())),
            "{logical}"
        );
    }
    for logical in [
        "ArrowLeft",
        "ArrowRight",
        "ArrowUp",
        "Home",
        "End",
        "Escape",
    ] {
        assert!(
            !key_may_edit_draft(&key(logical, Default::default())),
            "{logical}"
        );
    }
    for logical in ["x", "v", "z", "y", "b", "i", "u"] {
        assert!(key_may_edit_draft(&key(logical, CTRL)), "{logical}");
    }
    for logical in ["c", "a", "ArrowLeft"] {
        assert!(!key_may_edit_draft(&key(logical, CTRL)), "{logical}");
    }
}

#[test]
fn speech_fence_is_set_during_real_editor_routing_before_any_text_commit() {
    for composition in [false, true] {
        let mut f = Fixture::new(false, "语音草稿");
        f.focus();
        f.ui.media
            .speech
            .set(Arc::new(nanatype::app::speech::State {
                phase: nanatype_speech::controller::Phase::Countdown,
                remaining: 1,
                ..Default::default()
            }));
        let base_version =
            f.ui.input
                .draft_fence
                .with_untracked(|fence| fence.version());
        f.key("ArrowLeft", Default::default());
        assert!(
            f.ui.input
                .draft_fence
                .with_untracked(|fence| fence.allows_dictation(base_version))
        );
        if composition {
            f.event(InputPayload::Composition(CompositionInput::Start));
            // Start arrives before preedit text; the fence must already exist.
            assert_eq!(f.text(), "语音草稿");
            assert!(
                f.ui.input
                    .draft_fence
                    .with_untracked(|fence| fence.is_composing())
            );
        } else {
            f.key("a", Default::default());
        }
        assert!(
            !f.ui
                .input
                .draft_fence
                .with_untracked(|fence| fence.allows_dictation(base_version))
        );
        assert!(
            f.pending
                .iter()
                .any(|m| matches!(m, Msg::Speech(SpeechMsg::Edit)))
                || f.messages
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|m| matches!(m, Msg::Speech(SpeechMsg::Edit)))
        );
    }
}

#[test]
fn popup_triggers_anchor_above_clicked_button_and_clamp_inside_input() {
    use nana_ui::runtime::PopoverPlacement;
    use nana_ui_devtools::agent::AgentSession;

    let mut f = Fixture::new(false, "");
    f.session.set_viewport(640, 520, 1.0).unwrap();
    f.session.flush().unwrap();

    for (key, panel_key, panel, expected_side) in [
        (
            "input-tb-stickers",
            "input-popup-stickers",
            nanatype::ui::InputPopupPanel::Stickers,
            PopoverPlacement::Top,
        ),
        (
            "input-tb-color",
            "input-popup-color",
            nanatype::ui::InputPopupPanel::Color,
            PopoverPlacement::Top,
        ),
        (
            "input-tb-cheatsheet",
            "input-popup-cheatsheet",
            nanatype::ui::InputPopupPanel::CheatSheet,
            PopoverPlacement::Top,
        ),
        (
            "input-status-output",
            "input-overlay-output",
            nanatype::ui::InputPopupPanel::Output,
            PopoverPlacement::Bottom,
        ),
        (
            "input-status-appearance",
            "input-overlay-appearance",
            nanatype::ui::InputPopupPanel::Appearance,
            PopoverPlacement::Bottom,
        ),
        (
            "input-status-settings",
            "input-overlay-quick-settings",
            nanatype::ui::InputPopupPanel::QuickSettings,
            PopoverPlacement::Bottom,
        ),
        (
            "input-status-mode",
            "input-overlay-mode",
            nanatype::ui::InputPopupPanel::Mode,
            PopoverPlacement::Top,
        ),
        (
            "input-character-picker",
            "input-overlay-character",
            nanatype::ui::InputPopupPanel::Character,
            PopoverPlacement::Top,
        ),
    ] {
        let btn = f
            .session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.agent_path.as_deref().is_some_and(|p| p.ends_with(key)))
            .unwrap_or_else(|| panic!("missing {key}"))
            .bounds;
        f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
        f.settle(250);
        f.click(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
        assert_eq!(f.ui.input.popup.get_untracked(), panel, "{key}");
        f.settle(250);

        let panel_b = f
            .session
            .accessibility_dump()
            .into_iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with(panel_key))
            })
            .unwrap_or_else(|| panic!("missing {panel_key} for {key}"))
            .bounds;
        assert!(
            panel_b.x >= -0.5 && panel_b.x + panel_b.width <= 640.5,
            "{key}: panel_b={panel_b:?}"
        );
        assert!(
            panel_b.y >= -0.5 && panel_b.y + panel_b.height <= 520.5,
            "{key}: panel_b={panel_b:?}"
        );
        match expected_side {
            PopoverPlacement::Top => assert!(
                panel_b.y + panel_b.height <= btn.y + 1.0,
                "{key}: expected above {btn:?}, got {panel_b:?}"
            ),
            PopoverPlacement::Bottom => assert!(
                panel_b.y >= btn.y + btn.height - 1.0,
                "{key}: expected below {btn:?}, got {panel_b:?}"
            ),
            _ => {}
        }
        // Toggle closed by clicking the trigger again.
        f.click(btn.x + btn.width / 2.0, btn.y + btn.height / 2.0);
        assert_eq!(
            f.ui.input.popup.get_untracked(),
            nanatype::ui::InputPopupPanel::None,
            "{key}"
        );
        f.settle(250);
    }

    // Compact mode (360x380): Size stays directly on the toolbar; MoreTools opens above
    // input-tb-more and jumping to Font stays inside 360x380.
    f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
    f.session.set_viewport(360, 380, 1.0).unwrap();
    f.settle(250);
    let dump = f.session.accessibility_dump();
    assert!(
        dump.iter().any(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-tb-size"))
        }),
        "Size tool must remain accessible directly on compact toolbar"
    );
    let more_btn = dump
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-tb-more"))
        })
        .expect("missing input-tb-more")
        .bounds;
    f.click(
        more_btn.x + more_btn.width / 2.0,
        more_btn.y + more_btn.height / 2.0,
    );
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::MoreTools
    );
    f.settle(250);
    let font_row = f
        .session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-more-font"))
        })
        .expect("missing input-more-font")
        .bounds;
    f.click(
        font_row.x + font_row.width / 2.0,
        font_row.y + font_row.height / 2.0,
    );
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::Font
    );
    f.settle(250);
    let font_b = f
        .session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-popup-font"))
        })
        .expect("missing input-popup-font")
        .bounds;
    assert!(
        font_b.x >= -0.5
            && font_b.x + font_b.width <= 360.5
            && font_b.y >= -0.5
            && font_b.y + font_b.height <= more_btn.y + 1.0,
        "compact Font popover out of bounds: font_b={font_b:?}, more_btn={more_btn:?}"
    );
}

#[test]
fn im_titlebar_and_script_titlebar_fit_cleanly_at_minimum_sizes() {
    use nana_ui_devtools::agent::AgentSession;
    let mut f = Fixture::new(false, "hi");
    for (w, h) in [(360u32, 380u32), (440, 520)] {
        f.session.set_viewport(w, h, 1.0).unwrap();
        f.session.flush().unwrap();
        let nodes = f.session.accessibility_dump();
        for key in [
            "input-title-bar",
            "input-chat-filter",
            "input-titlebar-pin",
            "input-status-output",
            "input-status-appearance",
            "input-status-settings",
            "input-chat",
            "input-composer-card",
            "input-footer-send",
        ] {
            let n = nodes
                .iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.rsplit('/').next() == Some(key))
                })
                .unwrap_or_else(|| panic!("missing {key} at {w}x{h}"));
            assert!(
                n.bounds.width > 0.0
                    && n.bounds.height > 0.0
                    && n.bounds.x >= -0.5
                    && n.bounds.x + n.bounds.width <= w as f32 + 0.5
                    && n.bounds.y >= -0.5
                    && n.bounds.y + n.bounds.height <= h as f32 + 0.5,
                "control clipped at {w}x{h}: {key} => {:?}",
                n.bounds
            );
        }
        // Check horizontal clearance between filter button and first trailing control (`output`).
        let filter_b = &nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("input-chat-filter"))
            })
            .unwrap()
            .bounds;
        let output_b = &nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("input-status-output"))
            })
            .unwrap()
            .bounds;
        let settings_b = &nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("input-status-settings"))
            })
            .unwrap()
            .bounds;
        let pin_b = &nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("input-titlebar-pin"))
            })
            .unwrap()
            .bounds;
        assert!(
            output_b.x > filter_b.x + filter_b.width + 4.0,
            "drag gap too small at {w}x{h}: filter={filter_b:?}, output={output_b:?}"
        );
        assert!(
            pin_b.x > settings_b.x + settings_b.width,
            "pin must sit after settings at {w}x{h}: settings={settings_b:?}, pin={pin_b:?}"
        );
    }

    // Verify Script window's custom AppTitleBar fits cleanly at minimum and default sizes.
    let script_id = DocumentId::new(3).unwrap();
    let mut script_doc = RuntimeDocument::new(script_id);
    script_doc
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
        .unwrap();
    let ui = f.ui;
    script_doc
        .context_mut()
        .mount_view_root(script_id, move || input::script_window(ui))
        .unwrap();
    let mut script_session = RuntimeAgentSession::new(script_doc, 400, 520).unwrap();
    for (w, h) in [(320u32, 360u32), (400, 520)] {
        script_session.set_viewport(w, h, 1.0).unwrap();
        script_session.flush().unwrap();
        let nodes = script_session.accessibility_dump();
        for key in ["script-title-bar", "script-window-empty-import"] {
            let n = nodes
                .iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.rsplit('/').next() == Some(key))
                })
                .unwrap_or_else(|| panic!("missing {key} at {w}x{h}"));
            assert!(
                n.bounds.width > 0.0
                    && n.bounds.height > 0.0
                    && n.bounds.x >= -0.5
                    && n.bounds.x + n.bounds.width <= w as f32 + 0.5
                    && n.bounds.y >= -0.5
                    && n.bounds.y + n.bounds.height <= h as f32 + 0.5,
                "script control clipped at {w}x{h}: {key} => {:?}",
                n.bounds
            );
        }
    }
}

#[test]
fn im_composer_editor_autogrows_between_single_line_and_max_height() {
    use nana_ui_devtools::agent::AgentSession;
    let mut f = Fixture::new(false, "单行草稿");
    f.session.set_viewport(440, 520, 1.0).unwrap();
    f.session.flush().unwrap();
    let single = f.bounds();
    assert!(
        single.height >= 30.0 && single.height <= 56.0,
        "single-line height out of range: {single:?}"
    );

    let three_lines = "第一行\n第二行\n第三行";
    f.ui.editor
        .draft
        .set(Arc::new(nanatype_model::Document::plain(three_lines)));
    f.session.flush().unwrap();
    let multi = f.bounds();
    assert!(
        multi.height > single.height + 15.0 && multi.height <= 126.0,
        "multi-line height should grow: single={single:?}, multi={multi:?}"
    );

    let long_lines = (1..=20)
        .map(|i| format!("第{i}行内容"))
        .collect::<Vec<_>>()
        .join("\n");
    f.ui.editor
        .draft
        .set(Arc::new(nanatype_model::Document::plain(&long_lines)));
    f.session.flush().unwrap();
    let capped = f.bounds();
    assert!(
        capped.height >= multi.height && capped.height <= 132.0,
        "long draft should cap near 120px: {capped:?}"
    );
    let send_b = f
        .session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-footer-send"))
        })
        .unwrap()
        .bounds;
    assert!(
        send_b.y + send_b.height <= 520.5,
        "footer must remain inside 520px viewport: {send_b:?}"
    );
}

#[test]
fn configured_input_opacity_updates_root_node_opacity() {
    let mut f = Fixture::new(false, "");
    f.session.flush().unwrap();

    let root_opacity = |session: &RuntimeAgentSession| {
        let cx = session.document().context();
        let chat_pane = cx
            .world()
            .document_order(session.document().document())
            .into_iter()
            .find(|id| {
                cx.assembly_path(*id)
                    .is_some_and(|p| p.rsplit('/').next() == Some("input-chat-pane"))
            })
            .expect("input-chat-pane is mounted");
        let root = cx.world().parent_id(chat_pane).expect("input-window root");
        cx.world().node_style(root).map(|s| s.layout.opacity)
    };

    assert_eq!(root_opacity(&f.session), Some(None));

    f.ui.chrome.settings.update(|s| {
        Arc::make_mut(s).general.input_opacity = 0.65;
    });
    f.session.flush().unwrap();
    assert_eq!(root_opacity(&f.session), Some(Some(0.65)));

    f.ui.chrome.settings.update(|s| {
        Arc::make_mut(s).general.input_opacity = 0.05;
    });
    f.session.flush().unwrap();
    assert_eq!(root_opacity(&f.session), Some(Some(0.2)));
}

#[test]
fn im_chat_collapse_expands_editor_above_default_cap_and_restores_cleanly() {
    use nana_ui_devtools::agent::AgentSession;
    let mut f = Fixture::new(false, "第一行\n第二行");
    f.session.set_viewport(480, 560, 1.0).unwrap();
    f.session.flush().unwrap();
    let expanded_chat_editor = f.bounds();
    assert!(
        expanded_chat_editor.height <= 126.0,
        "with chat open, editor is capped near IM_EDITOR_MAX_H: {expanded_chat_editor:?}"
    );

    let toggle_b = f
        .session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-chat-toggle"))
        })
        .expect("missing input-chat-toggle")
        .bounds;
    f.click(
        toggle_b.x + toggle_b.width / 2.0,
        toggle_b.y + toggle_b.height / 2.0,
    );
    assert!(
        f.pending
            .drain(..)
            .any(|m| matches!(m, Msg::Chat(nanatype::msg::ChatMsg::Toggle)))
    );

    f.ui.input.chat_open.set(false);
    f.session.flush().unwrap();
    let collapsed_chat_editor = f.bounds();
    assert!(
        collapsed_chat_editor.height > 200.0,
        "when chat pane is collapsed, editor should expand to fill window height: {collapsed_chat_editor:?}"
    );
    assert!(
        !f.session.accessibility_dump().iter().any(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.ends_with("input-chat-pane"))
                && n.bounds.height > 1.0
        }),
        "chat pane must be collapsed"
    );

    f.ui.input.chat_open.set(true);
    f.session.flush().unwrap();
    let restored_editor = f.bounds();
    assert!(
        restored_editor.height <= 126.0,
        "restoring chat pane must restore composer height: {restored_editor:?}"
    );
}

#[test]
fn inline_confirm_focuses_cancel_not_danger_when_armed() {
    use nana_ui::runtime::view::{IntoView, widget};
    use nanatype::ui::Stage;
    let skin = common::skin(nanatype_skin::DEFAULT_SKIN);
    let stage = Stage::new(
        Arc::new(nanatype_settings::Settings::default()),
        skin,
        nanatype::i18n::Locale::ZhCn,
    );
    let id = DocumentId::new(9).unwrap();
    let mut doc = RuntimeDocument::new(id);
    doc.context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
        .unwrap();
    doc.context_mut()
        .mount_view_root(id, move || {
            nanatype::ui::kit::confirm(
                stage,
                "确认删除？".to_owned(),
                "删除".to_owned(),
                |armed| {
                    widget(nana_ui::runtime::Button::new("Trigger"))
                        .key("confirm-trigger")
                        .on(move |_: &nana_ui::runtime::Activate| armed.set(true))
                        .into_any()
                },
                || Msg::Quit,
            )
        })
        .unwrap();
    let mut session = RuntimeAgentSession::new(doc, 400, 120).unwrap();
    for _ in 0..3 {
        session.flush().unwrap();
    }
    let trigger = session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some("confirm-trigger"))
        })
        .expect("missing confirm-trigger")
        .bounds;
    session
        .click_xy(
            trigger.x + trigger.width / 2.0,
            trigger.y + trigger.height / 2.0,
        )
        .unwrap();
    for _ in 0..3 {
        session.flush().unwrap();
    }
    let focused = session.accessibility_dump().into_iter().find(|n| n.focused);
    assert!(
        focused
            .as_ref()
            .and_then(|n| n.agent_path.as_deref())
            .is_some_and(|p| p.rsplit('/').next() == Some("confirm-cancel")),
        "arming inline confirm must focus confirm-cancel, got {focused:?}"
    );
}

#[test]
fn ux_refactor_offscreen_review_captures() {
    use nana_ui_devtools::agent::AgentSession;
    use nanatype_core::script::LineState;

    let save_shot = |session: &mut RuntimeAgentSession, name: &str| {
        if let Some(dir) = std::env::var_os("NANATYPE_UX_REVIEW_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            session
                .screenshot_png(dir.join(format!("{name}.png")))
                .unwrap();
        }
    };

    let find_key = |session: &RuntimeAgentSession, key: &str| {
        session.accessibility_dump().into_iter().find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some(key))
        })
    };

    let sync_onboard = |f: &mut Fixture| {
        f.settle(250);
        nanatype::ui::input::onboarding::sync_anchors(f.ui, f.session.document());
        f.settle(250);
    };

    // 1. Onboarding interactive pass-through & dark/light + compact shots
    let mut f = Fixture::new(false, "");
    f.ui.chrome.settings.update(|s| {
        let mut next = (**s).clone();
        next.general.onboarding_done = false;
        next.general.onboarding_step = 0;
        *s = Arc::new(next);
    });
    f.session.set_viewport(480, 560, 1.0).unwrap();
    sync_onboard(&mut f);
    assert!(find_key(&f.session, "input-onboarding").is_some());
    assert!(find_key(&f.session, "onboard-coach-card").is_none());
    // Blank draft must disable primary send button (avoiding dual-primary competition in Step 0).
    let send_empty = find_key(&f.session, "input-footer-send").expect("missing send button");
    assert!(
        send_empty.disabled,
        "send button must be disabled when draft is blank"
    );
    save_shot(&mut f.session, "01-onboard-step0-480x560-light");

    // Pointer pass-through check: clicking inside editor behind onboarding stage still hits editor.
    let editor_b = f.bounds();
    f.click(
        editor_b.x + editor_b.width / 2.0,
        editor_b.y + editor_b.height / 2.0,
    );
    assert!(
        find_key(&f.session, "input-onboarding").is_some(),
        "clicking editor must not be blocked by onboarding stage"
    );

    // Live chat stays hidden during onboarding so it cannot overlap the guide copy.
    f.ui.history
        .rows_raw
        .set(Arc::new(vec![Arc::new(nanatype_core::HistoryRow {
            key: 1,
            item: nanatype_model::HistoryItem {
                source: nanatype_model::SourceId::local(),
                kind: nanatype_model::SourceKind::Typewriter,
                line: Some(nanatype_model::LineId(1)),
                author: "奈奈".into(),
                avatar: None,
                doc: nanatype_model::Document::plain("大家好！欢迎来到直播间～"),
                at: 1,
                uid: None,
                reply: None,
                event: None,
            },
            reveal: None,
        })]));

    // Step 1 + auto-hide when Appearance popup opens
    f.ui.onboarding.step.set(1);
    sync_onboard(&mut f);
    assert!(
        find_key(&f.session, "input-chat").is_none(),
        "chat feed must stay hidden during onboarding so sent lines cannot overlap copy"
    );
    save_shot(&mut f.session, "02-onboard-step1-480x560-light");
    let open_app_b = find_key(&f.session, "input-status-appearance")
        .expect("missing real Appearance control")
        .bounds;
    f.click(
        open_app_b.x + open_app_b.width / 2.0,
        open_app_b.y + open_app_b.height / 2.0,
    );
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::Appearance
    );
    f.settle(250);
    assert!(find_key(&f.session, "input-onboarding-hidden").is_some());
    save_shot(&mut f.session, "06-onboard-popup-autohide");
    f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
    f.session.flush().unwrap();
    f.settle(300);

    // Step 2 in Dark theme
    f.session
        .document_mut()
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(true))
        .unwrap();
    f.ui.chrome.chrome_dark.set(true);
    f.ui.onboarding.step.set(2);
    sync_onboard(&mut f);
    save_shot(&mut f.session, "03-onboard-step2-480x560-dark");

    // Step 3 in Light theme + compact 360x380 Step 0
    f.session
        .document_mut()
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
        .unwrap();
    f.ui.chrome.chrome_dark.set(false);
    f.ui.onboarding.step.set(3);
    sync_onboard(&mut f);
    save_shot(&mut f.session, "04-onboard-step3-480x560-light");

    f.ui.onboarding.step.set(0);
    f.session.set_viewport(360, 380, 1.0).unwrap();
    sync_onboard(&mut f);
    save_shot(&mut f.session, "05-onboard-step0-360x380-compact");

    // 2. Main Workbench post-onboarding states + Floating Playback Pill + Popovers + Dialogs
    f.ui.chrome.settings.update(|s| {
        let mut next = (**s).clone();
        next.general.onboarding_done = true;
        next.output.display.enabled = false;
        *s = Arc::new(next);
    });
    f.ui.history.rows_raw.set(Arc::new(Vec::new()));
    f.session.set_viewport(480, 560, 1.0).unwrap();
    f.settle(250);
    save_shot(&mut f.session, "07-workbench-chat-open-empty-480x560");

    // The floating card stack does not shift the composer editor when a card comes.
    let bare_editor_y = f.bounds().y;
    f.ui.chrome
        .settings
        .update(|s| Arc::make_mut(s).general.script = true);
    f.settle(250);
    let carded_editor_y = f.bounds().y;
    assert!(
        (carded_editor_y - bare_editor_y).abs() <= 0.5,
        "floating card stack must not shift editor: bare_y={bare_editor_y}, carded_y={carded_editor_y}"
    );
    save_shot(&mut f.session, "09b-workbench-card-stack-480x560");
    f.ui.chrome
        .settings
        .update(|s| Arc::make_mut(s).general.script = false);
    f.settle(250);

    // Output popover: the switch is the only way to turn Spout2 on.
    let output_b = find_key(&f.session, "input-status-output").unwrap().bounds;
    f.click(
        output_b.x + output_b.width / 2.0,
        output_b.y + output_b.height / 2.0,
    );
    f.settle(300);
    assert!(find_key(&f.session, "input-output-spout-toggle").is_some());
    assert!(find_key(&f.session, "input-output-enable-spout").is_none());
    save_shot(&mut f.session, "10a-popover-output-spout-off-480x560");
    f.ui.chrome.settings.update(|s| {
        Arc::make_mut(s).output.display.enabled = true;
    });
    f.settle(250);
    assert!(find_key(&f.session, "input-output-obs-card").is_some());
    save_shot(&mut f.session, "10b-popover-output-spout-on-480x560");
    f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
    f.settle(300);

    let toggle_b = find_key(&f.session, "input-chat-toggle").unwrap().bounds;
    f.click(
        toggle_b.x + toggle_b.width / 2.0,
        toggle_b.y + toggle_b.height / 2.0,
    );
    assert!(
        f.pending
            .drain(..)
            .any(|m| matches!(m, Msg::Chat(nanatype::msg::ChatMsg::Toggle)))
    );
    f.ui.input.chat_open.set(false);
    f.settle(250);
    assert!(f.bounds().height > 200.0);
    save_shot(&mut f.session, "08-workbench-chat-collapsed-480x560");

    f.ui.input.chat_open.set(true);
    f.session.set_viewport(360, 380, 1.0).unwrap();
    f.settle(250);
    save_shot(&mut f.session, "09-workbench-compact-360x380");

    // Overflowed MoreTools -> Stroke -> Back to MoreTools flow at 360px
    let more_b = find_key(&f.session, "input-tb-more")
        .expect("input-tb-more")
        .bounds;
    f.click(
        more_b.x + more_b.width / 2.0,
        more_b.y + more_b.height / 2.0,
    );
    f.settle(300);
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::MoreTools
    );
    // The compact popover is shorter than its list: scroll the stroke row
    // out from under the card's edge before clicking it.
    let card_b = find_key(&f.session, "input-popup-more-tools")
        .expect("input-popup-more-tools")
        .bounds;
    f.wheel_at(
        card_b.x + card_b.width / 2.0,
        card_b.y + card_b.height / 2.0,
        -400.0,
    );
    f.settle(100);
    let stroke_b = find_key(&f.session, "input-more-stroke")
        .expect("input-more-stroke")
        .bounds;
    assert!(
        stroke_b.y + stroke_b.height <= card_b.y + card_b.height,
        "stroke row must scroll into the card"
    );
    f.click(
        stroke_b.x + stroke_b.width / 2.0,
        stroke_b.y + stroke_b.height / 2.0,
    );
    f.settle(300);
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::Stroke
    );
    let back_b = find_key(&f.session, "input-popup-more-back")
        .expect("input-popup-more-back")
        .bounds;
    save_shot(&mut f.session, "12b-popover-overflow-stroke-back-360x380");
    f.click(
        back_b.x + back_b.width / 2.0,
        back_b.y + back_b.height / 2.0,
    );
    f.settle(300);
    assert_eq!(
        f.ui.input.popup.get_untracked(),
        nanatype::ui::InputPopupPanel::MoreTools
    );
    f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
    f.settle(300);

    f.session.set_viewport(480, 560, 1.0).unwrap();
    f.settle(250);
    for (btn_key, panel, shot_name) in [
        (
            "input-status-appearance",
            nanatype::ui::InputPopupPanel::Appearance,
            "10c-popover-appearance-480x560",
        ),
        (
            "input-status-settings",
            nanatype::ui::InputPopupPanel::QuickSettings,
            "11-popover-quick-settings-480x560",
        ),
        (
            "input-chat-filter",
            nanatype::ui::InputPopupPanel::ChatFilter,
            "11b-popover-chat-filter-480x560",
        ),
        (
            "input-tb-phrases",
            nanatype::ui::InputPopupPanel::Phrases,
            "11c-popover-phrases-empty-480x560",
        ),
        (
            "input-tb-size",
            nanatype::ui::InputPopupPanel::Size,
            "12-popover-size-panel-480x560",
        ),
    ] {
        let b = find_key(&f.session, btn_key).expect(btn_key).bounds;
        f.click(b.x + b.width / 2.0, b.y + b.height / 2.0);
        assert_eq!(f.ui.input.popup.get_untracked(), panel);
        f.session.flush().unwrap();
        f.settle(300);
        if panel == nanatype::ui::InputPopupPanel::ChatFilter {
            assert!(find_key(&f.session, "input-chat-filter-connect").is_some());
            // The list style switch shares the filters' row and fits in it.
            let row = find_key(&f.session, "input-chat-filter-row")
                .expect("filter row")
                .bounds;
            let style = find_key(&f.session, "input-chat-filter-style")
                .expect("style switch")
                .bounds;
            assert!(
                style.y >= row.y - 0.5
                    && style.y + style.height <= row.y + row.height + 0.5
                    && style.x + style.width <= row.x + row.width + 0.5,
                "style {style:?} outside filter row {row:?}"
            );
        }
        save_shot(&mut f.session, shot_name);
        f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
        f.session.flush().unwrap();
        f.settle(300);
    }

    f.ui.input.close_prompt_open.set(true);
    for _ in 0..3 {
        f.session.flush().unwrap();
    }
    f.settle(300);
    save_shot(&mut f.session, "13-dialog-close-480x560");
    f.ui.input.close_prompt_open.set(false);
    for _ in 0..3 {
        f.session.flush().unwrap();
    }
    f.settle(300);

    f.ui.input
        .popup
        .set(nanatype::ui::InputPopupPanel::Playbook);
    for _ in 0..3 {
        f.session.flush().unwrap();
    }
    f.settle(300);
    save_shot(&mut f.session, "14-dialog-playbook-480x560");
    f.ui.input.popup.set(nanatype::ui::InputPopupPanel::None);
    for _ in 0..3 {
        f.session.flush().unwrap();
    }
    f.settle(300);

    // 3. Quick Input Bar
    let quick_ui = f.ui;
    quick_ui.chrome.settings.update(|s| {
        let mut next = (**s).clone();
        next.general.characters[0].name = "七海".to_owned();
        *s = Arc::new(next);
    });
    quick_ui
        .chat
        .twitch
        .set(Arc::new(nanatype::app::twitch::State {
            sending: true,
            ..Default::default()
        }));
    quick_ui.input.quick_text.set("你好！".to_owned());
    let quick_id = DocumentId::new(20).unwrap();
    let mut quick_doc = RuntimeDocument::new(quick_id);
    quick_doc
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
        .unwrap();
    quick_doc
        .context_mut()
        .mount_view_root(quick_id, move || {
            nanatype::ui::quick::quick_window(quick_ui)
        })
        .unwrap();
    let (qw, qh) = nanatype::windows::QUICK_SIZE;
    let mut quick_session = RuntimeAgentSession::new(quick_doc, qw as u32, qh as u32).unwrap();
    quick_session.flush().unwrap();
    save_shot(&mut quick_session, "15-quick-input-bar");

    // 4. Script Companion Window (inactive banner + confirm armed focus)
    let script_ui = f.ui;
    script_ui.chrome.settings.update(|s| {
        let mut next = (**s).clone();
        next.general.input_mode = nanatype_settings::InputMode::Compose;
        *s = Arc::new(next);
    });
    script_ui
        .input
        .script
        .set(Some(Arc::new(nanatype::app::script::View {
            title: "示例台本".to_owned(),
            lines: vec![
                nanatype::app::script::LineView {
                    text: "第一句台词示例".to_owned(),
                    paragraph: false,
                    state: LineState::Sent,
                },
                nanatype::app::script::LineView {
                    text: "第二句当前台词".to_owned(),
                    paragraph: true,
                    state: LineState::Pending,
                },
                nanatype::app::script::LineView {
                    text: "第三句待播台词".to_owned(),
                    paragraph: false,
                    state: LineState::Pending,
                },
            ],
            cursor: 1,
            sent: 1,
            loaded: true,
        })));
    let script_id = DocumentId::new(21).unwrap();
    let mut script_doc = RuntimeDocument::new(script_id);
    script_doc
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
        .unwrap();
    script_doc
        .context_mut()
        .mount_view_root(script_id, move || input::script_window(script_ui))
        .unwrap();
    let mut script_session = RuntimeAgentSession::new(script_doc, 420, 520).unwrap();
    for _ in 0..3 {
        script_session.flush().unwrap();
    }
    let close_b = find_key(&script_session, "script-close-btn")
        .expect("missing script-close-btn")
        .bounds;
    script_session
        .click_xy(
            close_b.x + close_b.width / 2.0,
            close_b.y + close_b.height / 2.0,
        )
        .unwrap();
    for _ in 0..3 {
        script_session.flush().unwrap();
    }
    let focused_script = script_session
        .accessibility_dump()
        .into_iter()
        .find(|n| n.focused);
    assert!(
        focused_script
            .as_ref()
            .and_then(|n| n.agent_path.as_deref())
            .is_some_and(|p| p.rsplit('/').next() == Some("confirm-cancel")),
        "script close confirm must focus confirm-cancel"
    );
    save_shot(&mut script_session, "16-script-window-inactive-confirm");

    // 5. Settings Window pages
    let settings_ui = f.ui;
    settings_ui
        .chat
        .twitch
        .set(Arc::new(nanatype::app::twitch::State {
            account: nanatype_chat::twitch::AccountState::SignedOut,
            sending: true,
            ..Default::default()
        }));
    let settings_id = DocumentId::new(22).unwrap();
    let mut settings_doc = RuntimeDocument::new(settings_id);
    settings_doc
        .context_mut()
        .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
        .unwrap();
    settings_doc
        .context_mut()
        .mount_view_root(settings_id, move || {
            nanatype::ui::settings::settings_window(settings_ui)
        })
        .unwrap();
    let mut settings_session = RuntimeAgentSession::new(settings_doc, 920, 680).unwrap();
    for (route, platform, shot) in [
        (
            nanatype::ui::settings::SettingsRoute::About,
            nanatype::ui::sources::PlatformTab::Bilibili,
            "17-settings-about",
        ),
        (
            nanatype::ui::settings::SettingsRoute::DanmakuHistory(
                nanatype::ui::settings::DanmakuHistoryTab::Platforms,
            ),
            nanatype::ui::sources::PlatformTab::Twitch,
            "18-settings-platforms-twitch",
        ),
        (
            nanatype::ui::settings::SettingsRoute::LookPlayback(
                nanatype::ui::settings::LookPlaybackTab::Components,
            ),
            nanatype::ui::sources::PlatformTab::Bilibili,
            "19-settings-characters",
        ),
        (
            nanatype::ui::settings::SettingsRoute::AssetsVoice(
                nanatype::ui::settings::AssetsVoiceTab::Voice,
            ),
            nanatype::ui::sources::PlatformTab::Bilibili,
            "20-settings-speech",
        ),
    ] {
        settings_ui.settings_ui.route.set(route);
        settings_ui.settings_ui.platform_tab.set(platform);
        // The characters are edited in the menu on Appearance & Playback.
        settings_ui
            .settings_ui
            .character_menu
            .set(shot == "19-settings-characters");
        for _ in 0..3 {
            settings_session.flush().unwrap();
        }
        save_shot(&mut settings_session, shot);
    }
}
