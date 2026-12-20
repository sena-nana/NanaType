//! Windowless acceptance of the quick input bar: its view, keys and the
//! plain text it sends.
mod common;

use nana_ui::NanaTextShaper;
use nana_ui::runtime::{DocumentId, Entity, RuntimeDocument};
use nana_ui::runtime::{HeadlessInput, StableNodeId, TextInput};
use nana_ui_devtools::agent::RuntimeAgentSession;
use nana_ui_platform::{
    CommittedText, CompositionInput, InputModifiers, InputPayload, KeyInput, KeyState,
};
use nanatype::host::test_support::{quick_key, quick_send_key};
use nanatype::msg::Msg;
use nanatype::ui::quick;
use nanatype_settings::{Hotkey, Settings};
use std::sync::Arc;
use std::sync::Mutex;

struct Fixture {
    ui: nanatype::ui::Ui,
    session: RuntimeAgentSession,
    field: Entity<TextInput>,
    input: HeadlessInput,
    shaper: NanaTextShaper,
    messages: Arc<Mutex<Vec<Msg>>>,
}

impl Fixture {
    fn new() -> Self {
        Self::with_send(Some(Hotkey::bare("Enter")))
    }

    fn with_send(send: Option<Hotkey>) -> Self {
        let skin = common::skin("nanatype.halo");
        let mut settings = Settings::default();
        settings.hotkeys.input.send = send;
        let ui = nanatype::ui::Ui::new(Arc::new(settings), skin, nanatype::i18n::Locale::ZhCn);
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
            .unwrap();
        let (_, field) = doc
            .context_mut()
            .mount_view_root(id, move || quick::quick_window(ui))
            .unwrap();
        let messages = Arc::new(Mutex::new(Vec::new()));
        let observed = messages.clone();
        // Same callback as Host::mount.
        doc.context_mut()
            .on_key(field, move |key: &KeyInput| {
                quick_key(key)
                    .or_else(|| quick_send_key(key, ui))
                    .map(|m| observed.lock().unwrap().push(m))
                    .is_some()
            })
            .unwrap();
        let (w, h) = nanatype::windows::QUICK_SIZE;
        let mut session = RuntimeAgentSession::new(doc, w as u32, h as u32).unwrap();
        let input = HeadlessInput::bind(session.document_mut().context_mut(), id);
        let document = session.document().document();
        let cx = session.document_mut().context_mut();
        cx.focus_node(document, field.stable_id()).unwrap();
        session.flush().unwrap();
        Self {
            ui,
            session,
            field,
            input,
            shaper: NanaTextShaper::default(),
            messages,
        }
    }

    fn event(&mut self, payload: InputPayload) {
        self.input.advance(std::time::Duration::from_millis(16));
        self.input
            .route_shaped(
                self.session.document_mut().context_mut(),
                payload,
                Some(&mut self.shaper),
            )
            .unwrap();
        self.messages
            .lock()
            .unwrap()
            .extend(common::take_msgs(&mut self.session));
        self.session.flush().unwrap();
    }

    fn key(&mut self, name: &'static str) {
        self.key_with(name, InputModifiers::default());
    }

    fn key_with(&mut self, name: &'static str, modifiers: InputModifiers) {
        self.event(InputPayload::Key(KeyInput::named(
            "Unidentified",
            name,
            KeyState::Pressed,
            modifiers,
        )));
    }

    fn take(&self) -> Vec<Msg> {
        std::mem::take(&mut *self.messages.lock().unwrap())
    }

    fn value(&self) -> String {
        let cx = self.session.document().context();
        cx.read(self.field, |e| e.state.value.to_string()).unwrap()
    }
}

#[test]
fn the_bar_is_one_focused_field_without_toolbar_or_panels() {
    let f = Fixture::new();
    let doc = f.session.document();
    assert_eq!(
        doc.context().world().focused(doc.document()),
        Some(f.field.stable_id())
    );
    let nodes = f.session.accessibility_dump();
    for key in ["tb-bold", "tb-cheatsheet", "wb-appearance"] {
        let label = f.ui.now_t(key);
        assert!(
            !nodes
                .iter()
                .any(|n| n.label.as_deref() == Some(label.as_str())),
            "{key} in the quick bar"
        );
    }
    let send_label = f.ui.now_t("tb-send");
    assert!(
        nodes
            .iter()
            .any(|n| n.label.as_deref() == Some(send_label.as_str())),
        "tb-send button missing from the quick bar"
    );
    let field = f
        .session
        .document()
        .context()
        .world()
        .layout_box(f.field.stable_id())
        .unwrap();
    let (w, h) = nanatype::windows::QUICK_SIZE;
    assert!(field.width > w / 2.0 && field.y >= 0.0 && field.y + field.height <= h);
}

#[test]
fn configured_opacity_is_applied_to_the_bar_offscreen() {
    let mut f = Fixture::new();
    f.ui.chrome.settings.update(|settings| {
        Arc::make_mut(settings).general.quick_opacity = 0.42;
    });
    f.session.flush().unwrap();

    let cx = f.session.document().context();
    let field = cx
        .world()
        .document_order(f.session.document().document())
        .into_iter()
        .find(|id: &StableNodeId| {
            cx.assembly_path(*id)
                .is_some_and(|path| path.rsplit('/').next() == Some("quick-field"))
        })
        .expect("quick field is mounted");
    let bar = cx.world().parent_id(field).expect("quick bar parent");
    let opacity = cx.world().node_style(bar).map(|style| style.layout.opacity);
    assert_eq!(opacity, Some(Some(0.42)));
}

#[test]
fn enter_sends_the_typed_line_and_escape_hides_the_bar() {
    let mut f = Fixture::new();
    f.event(InputPayload::Text(CommittedText::new("hello [b] /shake")));
    assert_eq!(f.value(), "hello [b] /shake");
    assert_eq!(f.ui.input.quick_text.get_untracked(), "hello [b] /shake");
    f.take();
    f.key("Enter");
    assert!(matches!(
        f.take().as_slice(),
        [Msg::QuickSend(text)] if text == "hello [b] /shake"
    ));
    f.key("Escape");
    assert!(matches!(f.take().as_slice(), [Msg::QuickHide]));
}

#[test]
fn configured_send_key_is_shared_with_the_quick_bar() {
    let mut f = Fixture::with_send(Some(Hotkey::ctrl("Enter")));
    f.event(InputPayload::Text(CommittedText::new("hello")));
    f.take();

    // Enter is no longer a send key in either input mode.
    f.key("Enter");
    assert!(!f.take().iter().any(|m| matches!(m, Msg::QuickSend(_))));

    let ctrl = InputModifiers {
        control: true,
        ..InputModifiers::default()
    };
    f.key_with("Enter", ctrl);
    assert!(matches!(
        f.take().as_slice(),
        [Msg::QuickSend(text)] if text == "hello"
    ));
}

#[test]
fn enter_while_composing_commits_the_ime_text_without_sending() {
    let mut f = Fixture::new();
    for composition in [
        CompositionInput::Start,
        CompositionInput::Update {
            text: "nihao".into(),
            selection: None,
        },
    ] {
        f.event(InputPayload::Composition(composition));
    }
    f.take();
    f.key("Enter");
    assert!(
        !f.take().iter().any(|m| matches!(m, Msg::QuickSend(_))),
        "Enter during composition sent the line"
    );
    f.event(InputPayload::Composition(CompositionInput::Commit(
        "你好".into(),
    )));
    assert_eq!(f.value(), "你好");
}

#[test]
fn named_and_multi_characters_keep_field_wide_and_drop_shadow_visible() {
    use nanatype::ui::kit::float_shadow;

    for names in [vec!["奈奈"], vec!["奈奈", "小凛"]] {
        let mut settings = Settings::default();
        settings.general.characters = names
            .iter()
            .map(|name| nanatype_settings::Character {
                name: (*name).to_owned(),
                ..Default::default()
            })
            .collect();
        let skin = common::skin("nanatype.halo");
        let ui = nanatype::ui::Ui::new(Arc::new(settings), skin, nanatype::i18n::Locale::ZhCn);
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .set_theme_tokens(nanatype::ui::kit::theme::compile(false))
            .unwrap();
        doc.context_mut()
            .mount_view_root(id, move || quick::quick_window(ui))
            .unwrap();
        let (w, h) = nanatype::windows::QUICK_SIZE;
        let mut session = RuntimeAgentSession::new(doc, w as u32, h as u32).unwrap();
        for _ in 0..4 {
            session.flush().unwrap();
        }

        let dump = session.accessibility_dump();
        let find = |key: &str| {
            dump.iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.rsplit('/').next() == Some(key))
                })
                .cloned()
                .unwrap_or_else(|| panic!("missing {key} for {names:?}: {dump:#?}"))
        };
        let tag = find("quick-character-tag");
        let field = find("quick-field");
        let send = find("quick-send");

        assert!(
            tag.bounds.width > 0.0 && tag.bounds.width <= 120.0,
            "{names:?}: character tag width out of range: {:?}",
            tag.bounds
        );
        assert!(
            field.bounds.width >= 300.0,
            "{names:?}: quick-field collapsed: {:?}",
            field.bounds
        );
        assert!(
            send.bounds.x >= field.bounds.x + field.bounds.width - 0.5
                && send.bounds.x + send.bounds.width <= w + 0.5,
            "{names:?}: quick-send overflowed or overlapped field={:?} send={:?}",
            field.bounds,
            send.bounds
        );

        nana_ui_devtools::agent::AgentSession::set_clear(&mut session, Some([0.0, 0.0, 0.0, 0.0]));
        let (size, rgba) = session.screenshot_rgba().unwrap();
        let x0 = (tag.bounds.x.max(0.0) as u32).min(size.width);
        let y0 = (tag.bounds.y.max(0.0) as u32).min(size.height);
        let x1 = ((tag.bounds.x + tag.bounds.width).ceil() as u32).min(size.width);
        let y1 = ((tag.bounds.y + tag.bounds.height).ceil() as u32).min(size.height);
        let mut pill_colors = std::collections::HashSet::new();
        for py in y0..y1 {
            for px in x0..x1 {
                let p_idx = ((py * size.width + px) * 4) as usize;
                pill_colors.insert([
                    rgba[p_idx],
                    rgba[p_idx + 1],
                    rgba[p_idx + 2],
                    rgba[p_idx + 3],
                ]);
            }
        }
        assert!(
            pill_colors.len() > 4,
            "{names:?}: expected visible text pixels inside quick-character-tag ({:?}), got {} colors",
            tag.bounds,
            pill_colors.len()
        );

        let shadow_y = (size.height - float_shadow::PAD_BOTTOM as u32).saturating_add(4);
        let idx = ((shadow_y * size.width + size.width / 2) * 4) as usize;
        let alpha = rgba[idx + 3];
        assert!(
            alpha > 0 && alpha < 255,
            "{names:?}: expected translucent drop shadow under quick-window at y={shadow_y}, got alpha={alpha}"
        );
    }
}

#[test]
fn the_line_is_sent_as_plain_text_never_as_markup() {
    for text in [
        "hello [b]bold[/b] /shake @someone",
        "[pause 500] 不是标记",
        r"back\slash [",
    ] {
        let markup = nanatype_markup::serialize(&nanatype_model::Document::plain(text));
        let parsed = nanatype_markup::parse(&markup);
        assert_eq!(parsed.doc.plain_text(), text, "{markup}");
        assert_eq!(
            parsed.doc,
            nanatype_model::Document::plain(text),
            "{markup}"
        );
    }
}

#[test]
fn the_bar_field_is_flush_without_focus_border() {
    let f = Fixture::new();
    let doc = f.session.document();
    let world = doc.context().world();
    assert_eq!(world.focused(doc.document()), Some(f.field.stable_id()));
    let style = world.node_style(f.field.stable_id()).unwrap();
    assert_eq!(style.border_role(), None);
    let geom = world.text_input_geometry(f.field.stable_id()).unwrap();
    assert_eq!(geom.border, None);
    assert_eq!(geom.border_width, 0.0);
}
