//! Slim Input Workbench, permanent authoring/format toolbar, bordered status capsules,
//! expandable QQ-style upper chat pane, independent InputPopup panels, contextual banners,
//! close confirmation dialog, and standalone Script window.

mod common;

use std::{path::PathBuf, sync::Arc, time::Duration};

use nana_ui::runtime::StableNodeId;
use nana_ui_devtools::agent::{AccessibilityDumpNode, AgentSession, RuntimeAgentSession};
use nanatype::msg::{ChatMsg, EditorMsg, Msg, ProfileMsg, ScriptMsg, StickerMsg, WindowMsg};
use nanatype::ui::{InputPopupPanel, Ui, input, settings::Page};
use nanatype::windows::{CHAT_PANE_H, INPUT_MIN, INPUT_SIZE, TOOLBAR_H, WindowKind};
use nanatype_core::Cmd;
use nanatype_i18n::Locale;
use nanatype_model::{Entrance, EntranceKind};
use nanatype_settings::{InputMode, Lock, Settings};

fn compact_settings() -> Settings {
    let mut settings = Settings::default();
    settings.general.onboarding_done = true;
    settings
}

fn preview_settings() -> Settings {
    let mut settings = compact_settings();
    settings.general.input_skin_preview = true;
    settings
}

fn keyed(session: &RuntimeAgentSession, key: &str) -> AccessibilityDumpNode {
    session
        .accessibility_dump()
        .into_iter()
        .find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some(key))
        })
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn shown(session: &RuntimeAgentSession, key: &str) -> bool {
    session.accessibility_dump().iter().any(|n| {
        n.agent_path
            .as_deref()
            .is_some_and(|p| p.rsplit('/').next() == Some(key))
    })
}

fn settle(session: &mut RuntimeAgentSession) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CLOCK: AtomicU64 = AtomicU64::new(1);
    let now = Duration::from_secs(CLOCK.fetch_add(1, Ordering::Relaxed));
    session.document_mut().context_mut().advance_animations(now);
    session.document_mut().sync_presentation_clock(now);
    session.flush().unwrap();
}

fn click_node(session: &mut RuntimeAgentSession, node: AccessibilityDumpNode) {
    let bounds = node.bounds;
    let (x, y) = (
        bounds.x + bounds.width / 2.0,
        bounds.y + bounds.height / 2.0,
    );
    session
        .pointer_event(nana_ui::PointerPhase::Move, x, y, -1, 0)
        .unwrap();
    session.flush().unwrap();
    session.click_xy(x, y).unwrap();
    for _ in 0..3 {
        session.flush().unwrap();
    }
    settle(session);
}

fn click_keyed(session: &mut RuntimeAgentSession, key: &str) {
    settle(session);
    for _ in 0..3 {
        session.flush().unwrap();
    }
    click_node(session, keyed(session, key));
}

fn click_label(session: &mut RuntimeAgentSession, label: &str, role: &str) {
    settle(session);
    for _ in 0..3 {
        session.flush().unwrap();
    }
    let node = session
        .accessibility_dump()
        .into_iter()
        .find(|n| n.role == role && n.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing {role}: {label}"));
    click_node(session, node);
}

fn take_msgs(session: &mut RuntimeAgentSession) -> Vec<Msg> {
    session
        .document_mut()
        .context_mut()
        .take_program_messages()
        .into_iter()
        .filter_map(|m| m.downcast::<Msg>().ok().map(|b| *b))
        .collect()
}

fn tooltip_while_hovering(
    session: &mut RuntimeAgentSession,
    node: &AccessibilityDumpNode,
    moves: u64,
) -> Vec<bool> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CLOCK: AtomicU64 = AtomicU64::new(1_000_000_000);
    let (x, y) = (
        node.bounds.x + node.bounds.width / 2.0,
        node.bounds.y + node.bounds.height / 2.0,
    );
    (0..moves)
        .map(|i| {
            let dx = (i % 2) as f32 * 0.5;
            session
                .pointer_event(nana_ui::PointerPhase::Move, x + dx, y, -1, 0)
                .unwrap();
            session.flush().unwrap();
            let now = Duration::from_millis(CLOCK.fetch_add(16, Ordering::Relaxed));
            session.document_mut().context_mut().advance_animations(now);
            session.document_mut().sync_presentation_clock(now);
            session.flush().unwrap();
            let label = node.label.as_deref().unwrap_or_default();
            session.accessibility_dump().iter().any(|n| {
                n.role == "tooltip" && n.label.as_deref().is_some_and(|t| t.starts_with(label))
            })
        })
        .collect()
}

#[test]
fn input_ui_contains_no_text_kind_buttons() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ui/input");
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "rs") {
            let src = std::fs::read_to_string(&path).unwrap();
            assert!(
                !src.contains("ButtonKind::Text"),
                "ButtonKind::Text is forbidden in input chrome: {}",
                path.display()
            );
        }
    }
}

#[test]
fn the_input_skin_preview_plays_the_skins_animated_programs() {
    let ui = Ui::new(
        Arc::new(preview_settings()),
        common::skin("nanatype.forest"),
        Locale::ZhCn,
    );
    let mut session = common::session().mount(640, 240, move || input::input_window(ui));
    session.set_gpu_renderers(nanatype::ui::sweep::renderers());
    for _ in 0..3 {
        session.flush().unwrap();
    }
    assert!(nanatype::ui::shader_effects::input_animating(*ui));
    ui.settings
        .update(|s| Arc::make_mut(s).general.input_skin_preview = false);
    for _ in 0..3 {
        session.flush().unwrap();
    }
    assert!(!nanatype::ui::shader_effects::input_animating(*ui));
}

#[test]
fn slim_input_workbench_fits_default_and_minimum_sizes_with_single_top_toolbar() {
    let registry = common::registry();
    for locale in Locale::ALL {
        for dark in [false, true] {
            for (w, h, scale) in [
                (INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, 1.0),
                (INPUT_MIN.0 as u32, INPUT_MIN.1 as u32, 1.0),
                (INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, 1.5),
                (920, 480, 2.0),
            ] {
                let ui = Ui::new(
                    Arc::new(compact_settings()),
                    registry.load("nanatype.halo").unwrap().skin,
                    locale,
                );
                ui.chrome_dark.set(dark);
                let (mut session, (_, (editor, source, _))) = common::session()
                    .themed(dark)
                    .locale(locale)
                    .scale(scale)
                    .mount_output(w, h, move || input::input_window(ui));
                settle(&mut session);

                assert!(!shown(&session, "input-top-bar"));
                assert!(!shown(&session, "input-drawer"));
                assert!(!shown(&session, "input-overlay-layer"));
                assert!(!shown(&session, "input-chat-pane"));

                let toolbar = keyed(&session, "input-toolbar").bounds;
                assert!((toolbar.width - w as f32).abs() <= 1.0 / scale);
                assert!((toolbar.height - TOOLBAR_H).abs() <= 1.0 / scale);
                for key in [
                    "input-tb-stickers",
                    "input-tb-phrases",
                    "input-tb-effects",
                    "input-tb-voice",
                    "input-tb-voice-options",
                    "input-tb-color",
                    "input-tb-clear-format",
                ] {
                    let b = keyed(&session, key).bounds;
                    assert!(
                        b.width > 0.0
                            && b.x >= 0.0
                            && b.x + b.width <= w as f32 + 1.0 / scale
                            && b.y >= 0.0
                            && b.y + b.height <= toolbar.y + toolbar.height + 1.0 / scale,
                        "{locale:?} dark={dark} {w}x{h} {scale}x {key}: {b:?}"
                    );
                }
                assert!(!shown(&session, "input-skin-preview-toggle"));

                let port = keyed(&session, "input-preview-scroll").bounds;
                let footer = keyed(&session, "input-actions").bounds;
                assert!((port.width - w as f32).abs() <= 1.0 / scale);
                assert!(port.height >= 48.0, "editor visible: {port:?}");
                assert!((footer.y + footer.height - h as f32).abs() <= 1.0 / scale);

                for key in [
                    "input-status-chat",
                    "input-status-output",
                    "input-status-appearance",
                    "input-status-settings",
                    "input-status-mode",
                    "input-character-picker",
                    "input-footer-send",
                ] {
                    let b = keyed(&session, key).bounds;
                    assert!(
                        b.width > 0.0
                            && b.x >= 0.0
                            && b.x + b.width <= w as f32 + 1.0 / scale
                            && b.y >= footer.y - 1.0 / scale
                            && b.y + b.height <= footer.y + footer.height + 1.0 / scale,
                        "{locale:?} dark={dark} {w}x{h} {scale}x {key}: {b:?}"
                    );
                }
                assert!(!shown(&session, "input-status-windows"));
                assert!(!shown(&session, "input-status-playbook"));

                let ed_box = session
                    .document()
                    .context()
                    .world()
                    .layout_box(editor.stable_id())
                    .unwrap();
                assert!(
                    ed_box.width > 100.0 && ed_box.height >= 32.0,
                    "editor too small at {w}x{h}: {ed_box:?}"
                );
                let _ = source;
            }
        }
    }
}

#[test]
fn status_bar_lock_badge_and_multi_character_picker_reflect_state() {
    let mut s = compact_settings();
    s.general.characters.push(nanatype_settings::Character {
        name: "Sub".into(),
        ..Default::default()
    });
    s.overlays.history.lock = Lock::Locked;
    s.general.input_mode = InputMode::Mirror;
    let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), Locale::ZhCn);
    let mut session = common::session()
        .themed(false)
        .mount(INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, move || {
            input::input_window(ui)
        });
    settle(&mut session);

    assert!(shown(&session, "input-status-unlock"));
    assert!(shown(&session, "input-character-picker"));
    let status_b = keyed(&session, "input-status").bounds;
    assert!(
        status_b.width >= 120.0,
        "center status/reply slot keeps usable width when locked: {status_b:?}"
    );
    let mode_node = keyed(&session, "input-status-mode");
    assert!(
        mode_node
            .label
            .as_deref()
            .is_some_and(|l| l.contains(&ui.now_t("mode-mirror")))
    );

    click_keyed(&mut session, "input-status-unlock");
    let msgs = take_msgs(&mut session);
    let mut edited = (*ui.settings.get_untracked()).clone();
    for m in msgs {
        if let Msg::Edit(edit) = m {
            edit(&mut edited);
        }
    }
    assert_eq!(edited.overlays.history.lock, Lock::Interactive);
    assert_eq!(edited.overlays.display.lock, Lock::Interactive);
}

#[test]
fn expanded_upper_live_chat_stacks_above_toolbar_and_composer() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let expanded_h = (INPUT_SIZE.1 + CHAT_PANE_H) as u32;
    let mut session = common::session()
        .themed(false)
        .mount(INPUT_SIZE.0 as u32, expanded_h, move || {
            input::input_window(ui)
        });
    settle(&mut session);

    click_keyed(&mut session, "input-status-chat");
    assert!(take_msgs(&mut session)
        .into_iter()
        .any(|m| matches!(m, Msg::Chat(ChatMsg::Toggle))));

    ui.input_chat_open.set(true);
    settle(&mut session);
    assert!(shown(&session, "input-chat-pane"));

    let chat_b = keyed(&session, "input-chat-pane").bounds;
    let tb_b = keyed(&session, "input-toolbar").bounds;
    let ed_b = keyed(&session, "input-preview-scroll").bounds;
    let ft_b = keyed(&session, "input-actions").bounds;

    assert!(chat_b.height >= 120.0, "chat pane height: {chat_b:?}");
    assert!(chat_b.y + chat_b.height <= tb_b.y + 1.0);
    assert!(tb_b.y + tb_b.height <= ed_b.y + 1.0);
    assert!(ed_b.height >= 60.0, "composer height: {ed_b:?}");
    assert!(ed_b.y + ed_b.height <= ft_b.y + 1.0);
}

#[test]
fn input_popup_window_renders_all_panels_and_dispatches_multi_insert() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    nana_ui::set_background_image_url_base(base.clone());
    let out = base.join("target/sticker-drawer-acceptance");
    std::fs::create_dir_all(out.join("import-me")).unwrap();
    let folder = out.join("import-me").canonicalize().unwrap();

    let registry = common::registry();
    let mut s = compact_settings();
    s.assets.phrases.push(nanatype_settings::QuickPhrase {
        label: "打招呼".into(),
        markup: "大家好！".into(),
        send: false,
        hotkey: None,
    });
    s.assets.phrases.push(nanatype_settings::QuickPhrase {
        label: "下播".into(),
        markup: "今天就到这里！".into(),
        send: true,
        hotkey: Some(nanatype_settings::Hotkey::ctrl("Digit1")),
    });
    let ui = Ui::new(
        Arc::new(s.clone()),
        registry.load("nanatype.halo").unwrap().skin,
        Locale::ZhCn,
    );
    ui.skins
        .set(Arc::new(nanatype::ui::skin_rows(&registry, Locale::ZhCn)));
    ui.backup.update(|b| {
        Arc::make_mut(b).profiles = vec![("p1".into(), "直播预设".into())];
    });
    ui.stickers.set(Arc::new(vec![nanatype::ui::StickerRow {
        asset: "lib:dogs/dog".into(),
        name: "Dog".into(),
        lib: "dogs".into(),
        url: String::new(),
        height_em: 4.0,
        pack_title: "狗狗".into(),
    }]));

    let mut session = common::session()
        .themed(false)
        .mount(480, 420, move || input::popup_window(ui));
    settle(&mut session);

    // 1. Stickers popup inserts and stays open; accepts folder drop too.
    ui.input_popup.set(InputPopupPanel::Stickers);
    let (pw, ph) = InputPopupPanel::Stickers.size();
    session.set_viewport(pw as u32, ph as u32, 1.0).unwrap();
    settle(&mut session);
    assert!(shown(&session, "input-popup-stickers"));
    click_label(&mut session, "Dog", "button");
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::Stickers);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Editor(EditorMsg::Tool(nanatype::msg::Tool::Insert(
            nanatype_model::Inline::Atom(nanatype_model::Atom { height_em: 4.0, .. })
        )))
    )));

    ui.stickers.set(Arc::new(Vec::new()));
    settle(&mut session);
    assert!(shown(&session, "input-dock-sticker-image"));
    let port = keyed(&session, "input-dock-stickers-scroll").bounds;
    session
        .drop_files_xy(std::slice::from_ref(&folder), port.x + 8.0, port.y + 8.0)
        .unwrap();
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Sticker(StickerMsg::ImportFolders(ref dirs)) if dirs == &vec![folder.clone()]
    )));

    // 2. Phrases popup inserts phrase and stays open.
    ui.input_popup.set(InputPopupPanel::Phrases);
    settle(&mut session);
    assert!(shown(&session, "input-popup-phrases"));
    click_keyed(&mut session, "input-dock-phrase-0");
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::Phrases);
    // A phrase that goes straight on stream, and its hotkey, say so.
    let sends = keyed(&session, "input-dock-phrase-1");
    let label = sends.label.clone().unwrap_or_default();
    assert!(label.contains(&ui.now_t("dock-phrase-sends")), "{label}");
    assert!(label.contains("Ctrl+1"), "{label}");
    let plain = keyed(&session, "input-dock-phrase-0").label.unwrap_or_default();
    assert!(!plain.contains(&ui.now_t("dock-phrase-sends")), "{plain}");
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Editor(EditorMsg::InsertPhrase(0))
    )));

    // 3. Effects popup inserts wait + page and stays open.
    ui.input_popup.set(InputPopupPanel::Effects);
    settle(&mut session);
    assert!(shown(&session, "input-popup-effects"));
    click_label(&mut session, "250ms", "button");
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::Effects);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Editor(EditorMsg::Tool(nanatype::msg::Tool::Insert(
            nanatype_model::Inline::Marker(nanatype_model::Marker::Wait { ms: 250 })
        )))
    )));

    // 4. Merged Output & Windows popup
    ui.input_popup.set(InputPopupPanel::Output);
    let (ow, oh) = InputPopupPanel::Output.size();
    session.set_viewport(ow as u32, oh as u32, 1.0).unwrap();
    settle(&mut session);
    assert!(shown(&session, "input-overlay-output"));
    assert!(shown(&session, "input-output-spout-toggle"));
    assert!(shown(&session, "input-output-display-toggle"));
    assert!(shown(&session, "input-win-toggle-history"));
    assert!(shown(&session, "input-win-toggle-danmaku"));
    click_keyed(&mut session, "input-win-toggle-script");
    assert!(take_msgs(&mut session)
        .into_iter()
        .any(|m| matches!(m, Msg::Window(WindowMsg::Toggle(WindowKind::Script)))));
    // Reset is asked twice: the first click only arms it.
    click_keyed(&mut session, "input-win-reset-positions");
    assert!(!take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::Reset(_) | WindowMsg::ResetFloating)
    )));
    click_label(&mut session, &ui.now_t("wb-reset-positions"), "button");
    assert!(take_msgs(&mut session)
        .into_iter()
        .any(|m| matches!(m, Msg::Window(WindowMsg::ResetFloating))));
    click_keyed(&mut session, "input-output-play-sample");
    assert!(take_msgs(&mut session)
        .into_iter()
        .any(|m| matches!(m, Msg::PlaySample)));
    click_keyed(&mut session, "input-output-open-settings");
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::None);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SettingsTarget {
            page: Page::StreamExtend,
            subtab: 0,
            ..
        })
    )));

    // 5. Appearance popup (profiles + skins)
    ui.input_popup.set(InputPopupPanel::Appearance);
    let (aw, ah) = InputPopupPanel::Appearance.size();
    session.set_viewport(aw as u32, ah as u32, 1.0).unwrap();
    settle(&mut session);
    assert!(shown(&session, "input-overlay-appearance"));
    for _ in 0..8 {
        let node = keyed(&session, "input-skin-choice-nanatype.night");
        if node.bounds.y >= 56.0 && node.bounds.y + node.bounds.height <= ah - 4.0 {
            click_node(&mut session, node);
            break;
        }
        session.scroll_by(aw / 2.0, ah / 2.0, 0.0, -180.0).unwrap();
        settle(&mut session);
    }
    for m in take_msgs(&mut session) {
        if let Msg::Edit(edit) = m {
            edit(&mut s);
        }
    }
    assert_eq!(s.skin.id, "nanatype.night");
    // Profiles moved to the character popup: they change characters too.
    assert!(!shown(&session, "input-profile-choice-p1"));

    // 6. Character popup (rename & switch)
    ui.input_popup.set(InputPopupPanel::Character);
    let (cw, ch) = InputPopupPanel::Character.size();
    session.set_viewport(cw as u32, ch as u32, 1.0).unwrap();
    settle(&mut session);
    assert!(shown(&session, "input-overlay-character"));
    let speaker = keyed(&session, "input-character-speaker");
    assert!(session.click_node(speaker.id).unwrap());
    session.type_text("Miku").unwrap();
    for m in take_msgs(&mut session) {
        if let Msg::Edit(edit) = m {
            edit(&mut s);
        }
    }
    assert_eq!(s.general.active_character().name, "Miku");
    ui.settings.set(Arc::new(s.clone()));
    settle(&mut session);
    assert!(shown(&session, "input-profiles-hint"));
    for _ in 0..8 {
        let node = keyed(&session, "input-profile-choice-p1");
        if node.bounds.y >= 56.0 && node.bounds.y + node.bounds.height <= ch - 4.0 {
            click_node(&mut session, node);
            break;
        }
        session.scroll_by(cw / 2.0, ch / 2.0, 0.0, 180.0).unwrap();
        settle(&mut session);
    }
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Profile(ProfileMsg::Switch(ref id)) if id == "p1"
    )));
    // Opened again with a named character, the name sits behind Rename.
    ui.input_popup.set(InputPopupPanel::None);
    settle(&mut session);
    ui.input_popup.set(InputPopupPanel::Character);
    settle(&mut session);
    assert!(!shown(&session, "input-character-speaker"));
    click_keyed(&mut session, "input-character-rename");
    assert!(shown(&session, "input-character-speaker"));

    // 7. Mode popup (switch input mode)
    ui.input_popup.set(InputPopupPanel::Mode);
    let (mw, mh) = InputPopupPanel::Mode.size();
    session.set_viewport(mw as u32, mh as u32, 1.0).unwrap();
    settle(&mut session);
    assert!(shown(&session, "input-overlay-mode"));
    click_keyed(&mut session, "input-mode-choice-mirror");
    for m in take_msgs(&mut session) {
        if let Msg::Edit(edit) = m {
            edit(&mut s);
        }
    }
    assert_eq!(s.general.input_mode, InputMode::Mirror);
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::None);

    // 8. Quick Settings popup + close button
    ui.input_popup.set(InputPopupPanel::QuickSettings);
    let (qw, qh) = InputPopupPanel::QuickSettings.size();
    session.set_viewport(qw as u32, qh as u32, 1.0).unwrap();
    settle(&mut session);
    assert!(shown(&session, "input-overlay-quick-settings"));
    assert!(shown(&session, "input-quick-skin-preview"));
    assert!(shown(&session, "input-quick-playbook"));
    assert!(shown(&session, "input-quick-cheatsheet"));
    click_keyed(&mut session, "input-quick-replay");
    assert!(take_msgs(&mut session)
        .into_iter()
        .any(|m| matches!(m, Msg::Core(Cmd::Replay))));
    click_keyed(&mut session, "input-popup-close");
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::None);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None))
    )));

    // 9. Toolbar & overflow floating panels mount cleanly inside popup_window.
    for (panel, key) in [
        (InputPopupPanel::VoiceOptions, "input-popup-voice-options"),
        (InputPopupPanel::Color, "input-popup-color"),
        (InputPopupPanel::Size, "input-popup-size"),
        (InputPopupPanel::Font, "input-popup-font"),
        (InputPopupPanel::Align, "input-popup-align"),
        (InputPopupPanel::Stroke, "input-popup-stroke"),
        (InputPopupPanel::Ruby, "input-popup-ruby"),
        (InputPopupPanel::CheatSheet, "input-popup-cheatsheet"),
        (InputPopupPanel::MoreTools, "input-popup-more-tools"),
    ] {
        ui.input_popup.set(panel);
        let (pw, ph) = panel.size();
        session.set_viewport(pw as u32, ph as u32, 1.0).unwrap();
        settle(&mut session);
        assert!(shown(&session, key), "missing popup panel {key}");
    }
}

#[test]
fn permanent_toolbar_authoring_triggers_and_popovers_work_above_editor() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let out = base.join("target/sticker-drawer-acceptance");
    std::fs::create_dir_all(out.join("import-me")).unwrap();
    let folder = out.join("import-me").canonicalize().unwrap();

    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(640, 260, move || input::input_window(ui));
    settle(&mut session);

    // Authoring & formatting popup triggers toggle ui.input_popup & emit SetInputPopup.
    for (key, expected) in [
        ("input-tb-stickers", InputPopupPanel::Stickers),
        ("input-tb-phrases", InputPopupPanel::Phrases),
        ("input-tb-effects", InputPopupPanel::Effects),
        ("input-tb-effects", InputPopupPanel::None),
        ("input-tb-color", InputPopupPanel::Color),
        ("input-tb-size", InputPopupPanel::Size),
        ("input-tb-cheatsheet", InputPopupPanel::CheatSheet),
        ("input-tb-cheatsheet", InputPopupPanel::None),
    ] {
        click_keyed(&mut session, key);
        assert_eq!(ui.input_popup.get_untracked(), expected);
        assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
            m,
            Msg::Window(WindowMsg::SetInputPopup(p)) if p == expected
        )));
    }

    // Folder drop onto Stickers toolbar button opens Stickers popup and imports folders.
    let stickers_btn = keyed(&session, "input-tb-stickers").bounds;
    session
        .drop_files_xy(
            std::slice::from_ref(&folder),
            stickers_btn.x + stickers_btn.width / 2.0,
            stickers_btn.y + stickers_btn.height / 2.0,
        )
        .unwrap();
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::Stickers);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Sticker(StickerMsg::ImportFolders(_))
    )));
}

#[test]
fn contextual_banners_surface_when_active_and_hide_when_idle() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(640, 260, move || input::input_window(ui));
    settle(&mut session);

    assert!(!shown(&session, "input-no-output-banner"));
    assert!(!shown(&session, "input-playback-pill"));
    assert!(!shown(&session, "input-script-bar"));

    // No-output banner actions
    ui.input_no_output_hint.set(true);
    settle(&mut session);
    assert!(shown(&session, "input-no-output-banner"));
    click_keyed(&mut session, "input-no-output-open-display");
    let msgs = take_msgs(&mut session);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::Show(WindowKind::Display))))
    );
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::DismissNoOutputHint)))
    );

    ui.input_no_output_hint.set(true);
    settle(&mut session);
    click_keyed(&mut session, "input-no-output-connect-obs");
    assert_eq!(ui.input_popup.get_untracked(), InputPopupPanel::Output);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::Output))
    )));
    ui.input_popup.set(InputPopupPanel::None);
    ui.input_no_output_hint.set(false);

    // Playback pill shows while display is active or paused.
    let mut active_view = nanatype_core::DisplayView::empty(Entrance {
        kind: EntranceKind::None,
        ms: 0,
    });
    active_view.empty = false;
    active_view.continue_indicator = true;
    ui.display.set(Arc::new(active_view));
    settle(&mut session);
    assert!(shown(&session, "input-playback-pill"));
    click_keyed(&mut session, "input-playback-continue");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Core(Cmd::Continue)))
    );
    click_keyed(&mut session, "input-playback-skip");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Core(Cmd::Skip)))
    );
    click_keyed(&mut session, "input-playback-clear");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Core(Cmd::ClearDisplay)))
    );

    // Script mode surfaces 1-line compact bar (without embedded 200px upcoming list).
    ui.settings
        .update(|s| Arc::make_mut(s).general.input_mode = InputMode::Script);
    settle(&mut session);
    assert!(shown(&session, "input-script-bar"));
    assert!(!shown(&session, "input-script-upcoming"));
    click_keyed(&mut session, "input-script-open-window");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::Show(WindowKind::Script))))
    );
}

#[test]
fn close_confirmation_dialog_dispatches_quit_tray_remember_and_cancel() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(640, 260, move || input::input_window(ui));
    settle(&mut session);

    assert!(!shown(&session, "input-close-dialog"));
    ui.close_prompt_open.set(true);
    settle(&mut session);
    assert!(shown(&session, "input-close-dialog"));

    click_keyed(&mut session, "input-close-cancel");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::CancelClose)))
    );

    click_keyed(&mut session, "input-close-remember");
    click_keyed(&mut session, "input-close-tray");
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::ConfirmClose {
            quit: false,
            remember: true
        })
    )));

    click_keyed(&mut session, "input-close-quit");
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::ConfirmClose {
            quit: true,
            remember: true
        })
    )));
}

#[test]
fn standalone_script_window_shows_empty_state_import_form_and_outline() {
    use nanatype::app::script::{Form, LineView, View};
    use nanatype_core::script::LineState;

    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(400, 520, move || input::script_window(ui));
    settle(&mut session);

    // Empty state + 1-click import CTA.
    assert!(shown(&session, "script-window-empty-import"));
    click_keyed(&mut session, "script-window-empty-import");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::OpenImport { edit: false })))
    );

    // Import form stacks cleanly inside 400x520 and previews split lines.
    ui.script_form.set(Some(Arc::new(Form {
        source: "一。二！三？\n\n四。".into(),
        revision: 1,
        ..Default::default()
    })));
    settle(&mut session);
    assert!(shown(&session, "script-window-import"));
    for i in 0..4 {
        assert!(shown(&session, &format!("input-script-preview-{i}")));
    }
    ui.script_form.set(None);

    // Outline lists lines, hides read lines until expanded, and jumps on click.
    ui.script.set(Some(Arc::new(View {
        title: "开场".into(),
        lines: ["第一句。", "第二句。", "第三句。", "第四句。"]
            .into_iter()
            .enumerate()
            .map(|(i, text)| LineView {
                text: text.into(),
                paragraph: false,
                state: if i < 2 {
                    LineState::Sent
                } else {
                    LineState::Pending
                },
            })
            .collect(),
        cursor: 2,
        sent: 2,
        loaded: true,
    })));
    settle(&mut session);
    assert!(shown(&session, "input-script-outline-read"));
    assert!(!shown(&session, "input-script-line-0"));
    click_keyed(&mut session, "input-script-outline-read");
    assert!(shown(&session, "input-script-line-0"));
    click_keyed(&mut session, "input-script-line-3");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::Jump(3))))
    );
}

#[test]
fn fitted_preview_keeps_tall_canvases_scrollable_and_restores_full_size_when_space_returns() {
    let skin = common::skin("nanatype.halo");
    let mut settings = preview_settings();
    settings.skin.overrides.region = Some([1200.0, 1800.0]);
    let ui = Ui::new(Arc::new(settings), skin, Locale::ZhCn);
    let mut session = common::session().mount(640, 260, move || input::input_window(ui));
    for _ in 0..4 {
        session.flush().unwrap();
    }
    let port = keyed(&session, "input-preview-scroll");
    let canvas = StableNodeId::new(keyed(&session, "input-preview-canvas").id).unwrap();
    let original = session
        .document()
        .context()
        .world()
        .layout_box(canvas)
        .unwrap();
    session
        .scroll_by(2.0, port.bounds.y + 4.0, -10000.0, -10000.0)
        .unwrap();
    let world = session.document().context().world();
    let offset = world
        .scroll_offset(StableNodeId::new(port.id).unwrap())
        .unwrap();
    assert!(offset.x.abs() < 0.001);
    assert!(offset.y > 0.0);

    ui.settings
        .update(|s| Arc::make_mut(s).general.input_skin_preview = false);
    for _ in 0..4 {
        session.flush().unwrap();
    }
    let offset = session
        .document()
        .context()
        .world()
        .scroll_offset(StableNodeId::new(port.id).unwrap())
        .unwrap();
    assert_eq!((offset.x, offset.y), (0.0, 0.0));

    ui.settings
        .update(|s| Arc::make_mut(s).general.input_skin_preview = true);
    session.set_viewport(1800, 1200, 1.0).unwrap();
    for _ in 0..4 {
        session.flush().unwrap();
    }
    let fitted = keyed(&session, "input-preview-fit").bounds;
    assert!((fitted.width - original.width).abs() < 0.1);
}

#[test]
fn every_icon_in_the_toolbar_and_footer_has_a_tooltip() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(960, 420, move || input::input_window(ui));
    settle(&mut session);

    for key in [
        "dock-stickers",
        "tb-phrases",
        "wb-effects",
        "wb-voice",
        "speech-options",
        "tb-bold",
        "tb-color",
        "tb-clear-format",
        "tb-italic",
        "tb-underline",
        "tb-strike",
        "tb-size",
        "tb-font",
        "tb-align",
        "tb-stroke",
        "tb-ruby",
        "tb-source",
        "tb-cheatsheet",
    ] {
        let label = ui.now_t(key);
        let node = session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(&label))
            .unwrap_or_else(|| panic!("no button {label}"));
        let shown = tooltip_while_hovering(&mut session, &node, 2);
        assert!(shown.iter().all(|&s| s), "{key}: {shown:?}");
        session.hover_xy(10.0, 200.0).unwrap();
        settle(&mut session);
    }

    // Compact footer (< 560px) collapses status capsules to icon-only buttons with tooltips.
    let mut locked_settings = compact_settings();
    locked_settings.overlays.display.lock = Lock::Locked;
    let compact_ui = Ui::new(
        Arc::new(locked_settings),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut compact_session = common::session()
        .themed(false)
        .mount(480, 180, move || input::input_window(compact_ui));
    settle(&mut compact_session);
    for key in [
        "input-status-chat",
        "input-status-output",
        "input-status-unlock",
        "input-status-appearance",
        "input-status-settings",
        "input-status-mode",
        "input-character-picker",
    ] {
        let node = keyed(&compact_session, key);
        let shown = tooltip_while_hovering(&mut compact_session, &node, 2);
        assert!(shown.iter().all(|&s| s), "compact {key}: {shown:?}");
        compact_session.hover_xy(10.0, 90.0).unwrap();
        settle(&mut compact_session);
    }
}
