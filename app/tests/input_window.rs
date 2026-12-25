//! Slim Input Workbench, permanent authoring/format toolbar, bordered status capsules,
//! expandable QQ-style upper chat pane, independent InputPopup panels, contextual banners,
//! close confirmation dialog, and standalone Script window.

mod common;

use std::{path::PathBuf, sync::Arc, time::Duration};

use nana_ui_devtools::agent::{AccessibilityDumpNode, AgentSession, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::msg::{EditorMsg, LyricsMsg, Msg, ScriptMsg, StickerMsg, WindowMsg};
use nanatype::ui::{
    InputPopupPanel, Ui, input,
    settings::{DanmakuHistoryTab, SettingsRoute, StreamTab},
};
use nanatype::windows::{AppWindow, INPUT_MIN, INPUT_SIZE, OverlayId, TOOLBAR_H};
use nanatype_settings::{InputMode, Lock};

use common::{compact_settings, keyed, settle, take_msgs};

fn shown(session: &RuntimeAgentSession, key: &str) -> bool {
    common::maybe_keyed(session, key).is_some()
}

fn click_node(session: &mut RuntimeAgentSession, node: AccessibilityDumpNode) {
    common::click_node(session, &node);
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
fn slim_input_workbench_fits_default_and_minimum_sizes_with_single_top_toolbar() {
    let registry = common::registry();
    for locale in Locale::ALL {
        for dark in [false, true] {
            for (w, h, scale) in [
                (INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, 1.0),
                (INPUT_MIN.0 as u32, INPUT_MIN.1 as u32, 1.0),
                (INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, 1.5),
                (920, 560, 2.0),
            ] {
                let ui = Ui::new(
                    Arc::new(compact_settings()),
                    registry.load("nanatype.halo").unwrap().skin,
                    locale,
                );
                ui.chrome.chrome_dark.set(dark);
                let (mut session, (_, (editor, _))) = common::session()
                    .themed(dark)
                    .locale(locale)
                    .scale(scale)
                    .mount_output(w, h, move || input::input_window(ui));
                settle(&mut session);

                assert!(!shown(&session, "input-top-bar"));
                assert!(!shown(&session, "input-drawer"));
                assert!(!shown(&session, "input-overlay-layer"));
                assert!(shown(&session, "input-title-bar"));
                assert!(shown(&session, "input-chat"));
                assert!(shown(&session, "input-composer-card"));

                let titlebar = keyed(&session, "input-title-bar").bounds;
                assert!((titlebar.width - w as f32).abs() <= 1.0 / scale);
                for key in [
                    "input-chat-filter",
                    "input-titlebar-pin",
                    "input-status-output",
                    "input-status-appearance",
                    "input-status-settings",
                ] {
                    let b = keyed(&session, key).bounds;
                    assert!(
                        b.width > 0.0
                            && b.x >= 0.0
                            && b.x + b.width <= w as f32 + 1.0 / scale
                            && b.y >= 0.0
                            && b.y + b.height <= titlebar.y + titlebar.height + 1.0 / scale,
                        "{locale:?} dark={dark} {w}x{h} {scale}x {key}: {b:?}"
                    );
                }

                let toolbar = keyed(&session, "input-toolbar").bounds;
                assert!(
                    toolbar.width >= w as f32 - 20.0 && toolbar.width <= w as f32 + 1.0 / scale,
                    "toolbar width at {w}x{h}: {toolbar:?}"
                );
                assert!((toolbar.height - TOOLBAR_H).abs() <= 1.0 / scale);
                for key in [
                    "input-tb-stickers",
                    "input-tb-phrases",
                    "input-tb-effects",
                    "input-tb-voice",
                    "input-tb-voice-options",
                    "input-tb-color",
                    "input-tb-size",
                ] {
                    let b = keyed(&session, key).bounds;
                    assert!(
                        b.width > 0.0
                            && b.x >= 0.0
                            && b.x + b.width <= w as f32 + 1.0 / scale
                            && b.y >= toolbar.y - 1.0 / scale
                            && b.y + b.height <= toolbar.y + toolbar.height + 1.0 / scale,
                        "{locale:?} dark={dark} {w}x{h} {scale}x {key}: {b:?}"
                    );
                }
                assert!(
                    shown(&session, "input-tb-clear-format") || shown(&session, "input-tb-more"),
                    "{locale:?} dark={dark} {w}x{h} {scale}x: clear-format inline or in overflow"
                );
                assert!(!shown(&session, "input-skin-preview-toggle"));

                let footer = keyed(&session, "input-actions").bounds;
                assert!(
                    footer.y + footer.height <= h as f32 + 1.0 / scale
                        && footer.y + footer.height >= h as f32 - 14.0,
                    "footer near bottom at {w}x{h}: {footer:?}"
                );

                for key in [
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
    let mut session = common::session().themed(false).mount(
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move || input::input_window(ui),
    );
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
    let mut edited = (*ui.chrome.settings.get_untracked()).clone();
    for m in msgs {
        if let Msg::Settings(smsg) = m {
            let _ = common::apply_test_settings_msg(&mut edited, smsg);
        }
    }
    assert_eq!(edited.overlays.history.lock, Lock::Interactive);
    assert_eq!(edited.overlays.display.lock, Lock::Interactive);
}

#[test]
fn im_chat_pane_stacks_above_floating_composer_card() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session().themed(false).mount(
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move || input::input_window(ui),
    );
    settle(&mut session);

    assert!(shown(&session, "input-title-bar"));
    assert!(shown(&session, "input-chat"));
    assert!(shown(&session, "input-composer-card"));

    let bar_b = keyed(&session, "input-title-bar").bounds;
    let chat_b = keyed(&session, "input-chat").bounds;
    let card_b = keyed(&session, "input-composer-card").bounds;
    let tb_b = keyed(&session, "input-toolbar").bounds;
    let ed_b = keyed(&session, "input-composer-card").bounds;
    let ft_b = keyed(&session, "input-actions").bounds;

    assert!(bar_b.y + bar_b.height <= chat_b.y + 2.0);
    assert!(chat_b.height >= 120.0, "chat pane height: {chat_b:?}");
    assert!(chat_b.y + chat_b.height <= card_b.y + 1.0);
    assert!(tb_b.y + tb_b.height <= ft_b.y + 1.0);
    assert!(ed_b.height >= 110.0, "composer card height: {ed_b:?}");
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
    ui.media
        .skins
        .set(Arc::new(nanatype::ui::skin_rows(&registry, Locale::ZhCn)));
    ui.media
        .stickers
        .set(Arc::new(vec![nanatype::ui::StickerRow {
            asset: "lib:dogs/dog".into(),
            name: "Dog".into(),
            lib: "dogs".into(),
            url: String::new(),
            height_em: 4.0,
            pack_title: "狗狗".into(),
        }]));

    let mut session = common::session()
        .themed(false)
        .mount(680, 560, move || input::input_window(ui));
    settle(&mut session);

    // 1. Stickers popup inserts and stays open; accepts folder drop too.
    ui.input.popup.set(InputPopupPanel::Stickers);
    settle(&mut session);
    assert!(shown(&session, "input-popup-stickers"));
    assert!(!shown(&session, "input-popup-close"));
    click_label(&mut session, "Dog", "button");
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Stickers);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Editor(EditorMsg::Tool(nanatype::msg::Tool::Insert(
            nanatype_model::Inline::Atom(nanatype_model::Atom { height_em: 4.0, .. })
        )))
    )));

    ui.media.stickers.set(Arc::new(Vec::new()));
    settle(&mut session);
    // Empty: only the drop hint is left, without buttons.
    let hint = ui.now_t("tb-sticker-drop-hint");
    assert!(
        session
            .accessibility_dump()
            .iter()
            .any(|n| [&n.label, &n.value, &n.description]
                .iter()
                .any(|t| t.as_deref() == Some(hint.as_str()))),
        "empty stickers say where to drop a folder"
    );
    assert!(!shown(&session, "input-dock-sticker-image"));
    let port = keyed(&session, "input-dock-stickers-scroll").bounds;
    session
        .drop_files_xy(std::slice::from_ref(&folder), port.x + 8.0, port.y + 8.0)
        .unwrap();
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Sticker(StickerMsg::ImportFolders(ref dirs)) if dirs == &vec![folder.clone()]
    )));

    // 2. Phrases popup inserts phrase and stays open.
    ui.input.popup.set(InputPopupPanel::Phrases);
    settle(&mut session);
    assert!(shown(&session, "input-popup-phrases"));
    click_keyed(&mut session, "input-dock-phrase-0");
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Phrases);
    // A phrase that goes straight on stream, and its hotkey, say so.
    let sends = keyed(&session, "input-dock-phrase-1");
    let label = sends.label.clone().unwrap_or_default();
    assert!(label.contains(&ui.now_t("dock-phrase-sends")), "{label}");
    assert!(label.contains("Ctrl+1"), "{label}");
    let plain = keyed(&session, "input-dock-phrase-0")
        .label
        .unwrap_or_default();
    assert!(!plain.contains(&ui.now_t("dock-phrase-sends")), "{plain}");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Editor(EditorMsg::InsertPhrase(0))))
    );

    // 3. Effects popup inserts wait + page and stays open.
    ui.input.popup.set(InputPopupPanel::Effects);
    settle(&mut session);
    assert!(shown(&session, "input-popup-effects"));
    click_label(&mut session, "250ms", "button");
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Effects);
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Editor(EditorMsg::Tool(nanatype::msg::Tool::Insert(
            nanatype_model::Inline::Marker(nanatype_model::Marker::Wait { ms: 250 })
        )))
    )));

    // 4. Live Output popup
    ui.input.popup.set(InputPopupPanel::Output);
    settle(&mut session);
    assert!(shown(&session, "input-overlay-output"));
    assert!(shown(&session, "input-output-spout-toggle"));
    assert!(shown(&session, "input-output-display-toggle"));
    // Window controls and every other component are cards in the stack now.
    assert!(!shown(&session, "input-win-toggle-history"));
    assert!(!shown(&session, "input-win-toggle-danmaku"));
    assert!(!shown(&session, "input-win-toggle-lyrics"));
    assert!(!shown(&session, "input-win-toggle-script"));
    assert!(!shown(&session, "input-win-add-custom"));
    assert!(shown(&session, "input-card-history"));
    assert!(!shown(&session, "input-card-danmaku"));
    // Reset is asked twice: the first click only arms it.
    click_keyed(&mut session, "input-win-reset-positions");
    assert!(!take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::Reset(_) | WindowMsg::ResetFloating)
    )));
    click_label(&mut session, &ui.now_t("wb-reset-positions"), "button");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::ResetFloating)))
    );
    assert!(!shown(&session, "input-output-play-sample"));
    assert!(shown(&session, "input-output-obs-card"));
    // Spout2 is off by default: the size link says it needs that output.
    assert!(shown(&session, "input-output-obs-notice"));
    click_keyed(&mut session, "input-output-open-settings");
    let msgs = common::apply_ui_msgs(ui, take_msgs(&mut session));
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);
    assert!(msgs.into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::Stream(StreamTab::Output),
            ..
        })
    )));

    // 5. Appearance popup (skins)
    ui.input.popup.set(InputPopupPanel::Appearance);
    settle(&mut session);
    assert!(shown(&session, "input-overlay-appearance"));
    let app_box = keyed(&session, "input-overlay-appearance").bounds;
    for _ in 0..8 {
        // The skin grid is virtual: off-screen rows are not built yet.
        let node = common::maybe_keyed(&session, "input-skin-choice-nanatype.night");
        if let Some(node) = node.filter(|node| {
            node.bounds.y >= app_box.y + 4.0
                && node.bounds.y + node.bounds.height <= app_box.y + app_box.height - 4.0
        }) {
            click_node(&mut session, node);
            break;
        }
        session
            .scroll_by(
                app_box.x + app_box.width / 2.0,
                app_box.y + app_box.height / 2.0,
                0.0,
                -180.0,
            )
            .unwrap();
        settle(&mut session);
    }
    for m in take_msgs(&mut session) {
        if let Msg::Settings(smsg) = m {
            let _ = common::apply_test_settings_msg(&mut s, smsg);
        }
    }
    assert_eq!(s.skin.id, "nanatype.night");

    // 6. Character popup (rename & switch)
    ui.input.popup.set(InputPopupPanel::Character);
    settle(&mut session);
    assert!(shown(&session, "input-overlay-character"));
    click_keyed(&mut session, "input-character-rename");
    settle(&mut session);
    let speaker = keyed(&session, "input-character-speaker");
    assert!(session.click_node(speaker.id).unwrap());
    session.type_text("Miku").unwrap();
    for m in take_msgs(&mut session) {
        if let Msg::Settings(smsg) = m {
            let _ = common::apply_test_settings_msg(&mut s, smsg);
        }
    }
    assert_eq!(s.general.active_character().name, "Miku");
    ui.chrome.settings.set(Arc::new(s.clone()));
    settle(&mut session);
    // Opened again with a named character, the name sits behind Rename.
    ui.input.popup.set(InputPopupPanel::None);
    settle(&mut session);
    ui.input.popup.set(InputPopupPanel::Character);
    settle(&mut session);
    assert!(!shown(&session, "input-character-speaker"));
    click_keyed(&mut session, "input-character-rename");
    assert!(shown(&session, "input-character-speaker"));

    // 7. Mode popup (switch input mode)
    ui.input.popup.set(InputPopupPanel::Mode);
    settle(&mut session);
    assert!(shown(&session, "input-overlay-mode"));
    click_keyed(&mut session, "input-mode-choice-mirror");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    assert_eq!(
        ui.chrome.settings.get_untracked().general.input_mode,
        InputMode::Mirror
    );
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);

    // 8. Quick Settings popup + toggle closed via trigger
    ui.input.popup.set(InputPopupPanel::QuickSettings);
    settle(&mut session);
    assert!(shown(&session, "input-overlay-quick-settings"));
    assert!(!shown(&session, "input-popup-close"));
    assert!(shown(&session, "input-quick-playbook"));
    assert!(shown(&session, "input-quick-open-settings"));
    assert!(!shown(&session, "input-quick-cheatsheet"));
    click_keyed(&mut session, "input-status-settings");
    let msgs = common::apply_ui_msgs(ui, take_msgs(&mut session));
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);
    assert!(msgs.into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None))
    )));

    // 9. Toolbar & overflow floating panels mount cleanly as in-window Popovers.
    for (panel, key) in [
        (InputPopupPanel::VoiceOptions, "input-popup-voice-options"),
        (InputPopupPanel::Color, "input-popup-color"),
        (InputPopupPanel::Size, "input-popup-size"),
        (InputPopupPanel::Font, "input-popup-font"),
        (InputPopupPanel::Align, "input-popup-align"),
        (InputPopupPanel::Stroke, "input-popup-stroke"),
        (InputPopupPanel::Ruby, "input-popup-ruby"),
        (InputPopupPanel::CheatSheet, "input-popup-cheatsheet"),
    ] {
        ui.input.popup.set(panel);
        settle(&mut session);
        assert!(shown(&session, key), "missing popup panel {key}");
        assert!(
            !shown(&session, "input-popup-close"),
            "unexpected header close button on {key}"
        );
    }
    ui.input.popup.set(InputPopupPanel::None);
    session.set_viewport(440, 520, 1.0).unwrap();
    settle(&mut session);
    ui.input.popup.set(InputPopupPanel::MoreTools);
    settle(&mut session);
    assert!(shown(&session, "input-popup-more-tools"));
    assert!(!shown(&session, "input-popup-close"));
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

    // Authoring & formatting popover triggers toggle ui.input.popup, emit SetInputPopup,
    // and dismiss cleanly on outside click.
    for (key, expected) in [
        ("input-tb-stickers", InputPopupPanel::Stickers),
        ("input-tb-stickers", InputPopupPanel::None),
        ("input-tb-phrases", InputPopupPanel::Phrases),
        ("input-tb-phrases", InputPopupPanel::None),
        ("input-tb-effects", InputPopupPanel::Effects),
        ("input-tb-effects", InputPopupPanel::None),
        ("input-tb-color", InputPopupPanel::Color),
        ("input-tb-color", InputPopupPanel::None),
        ("input-tb-size", InputPopupPanel::Size),
        ("input-tb-size", InputPopupPanel::None),
        ("input-tb-cheatsheet", InputPopupPanel::CheatSheet),
        ("input-tb-cheatsheet", InputPopupPanel::None),
    ] {
        click_keyed(&mut session, key);
        let msgs = common::apply_ui_msgs(ui, take_msgs(&mut session));
        settle(&mut session);
        assert_eq!(ui.input.popup.get_untracked(), expected);
        assert!(msgs.into_iter().any(|m| matches!(
            m,
            Msg::Window(WindowMsg::SetInputPopup(p)) if p == expected
        )));
    }
    click_keyed(&mut session, "input-tb-color");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Color);
    session.click_xy(10.0, 200.0).unwrap();
    settle(&mut session);
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);

    // Folder drop onto Stickers toolbar button opens Stickers popup and imports folders.
    let stickers_btn = keyed(&session, "input-tb-stickers").bounds;
    session
        .drop_files_xy(
            std::slice::from_ref(&folder),
            stickers_btn.x + stickers_btn.width / 2.0,
            stickers_btn.y + stickers_btn.height / 2.0,
        )
        .unwrap();
    let msgs = common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Stickers);
    assert!(
        msgs.into_iter()
            .any(|m| matches!(m, Msg::Sticker(StickerMsg::ImportFolders(_))))
    );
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
        .mount(640, 380, move || input::input_window(ui));
    settle(&mut session);

    assert!(!shown(&session, "input-no-output-banner"));
    assert!(!shown(&session, "input-script-bar"));
    // History is always in use; the other cards only appear with their features.
    assert!(shown(&session, "input-card-add"));
    assert!(shown(&session, "input-card-history"));
    assert!(!shown(&session, "input-card-danmaku"));
    assert!(!shown(&session, "input-card-lyrics"));
    assert!(!shown(&session, "input-card-script"));

    // No-output banner actions
    ui.input.no_output_hint.set(true);
    settle(&mut session);
    assert!(shown(&session, "input-no-output-banner"));
    click_keyed(&mut session, "input-no-output-open-display");
    let msgs = take_msgs(&mut session);
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::Show(AppWindow::Overlay(OverlayId::Display)))
    )));
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::DismissNoOutputHint)))
    );

    ui.input.no_output_hint.set(true);
    settle(&mut session);
    click_keyed(&mut session, "input-no-output-connect-obs");
    let msgs = common::apply_ui_msgs(ui, take_msgs(&mut session));
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Output);
    assert!(msgs.into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::Output))
    )));
    ui.input.popup.set(InputPopupPanel::None);
    ui.input.no_output_hint.set(false);

    // The script card sits over the composer, right-aligned, and opens its panel.
    ui.chrome
        .settings
        .update(|s| Arc::make_mut(s).general.script = true);
    settle(&mut session);
    assert!(!shown(&session, "input-script-bar-slot"));
    assert!(!shown(&session, "input-script-pill"));
    let card = keyed(&session, "input-card-script").bounds;
    let composer = keyed(&session, "input-composer-card").bounds;
    assert!(
        card.y + card.height <= composer.y,
        "{card:?} over {composer:?}"
    );
    assert!(card.x + card.width <= composer.x + composer.width + 0.5);
    assert_eq!(
        keyed(&session, "input-card-script-text").label.as_deref(),
        Some(ui.now_t("script-empty-title").as_str())
    );
    assert!(!shown(&session, "input-card-script-back"));
    click_keyed(&mut session, "input-card-script");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Script);
    assert!(shown(&session, "input-script-card-empty"));
    click_keyed(&mut session, "input-script-card-window");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::Show(AppWindow::Script))))
    );
    ui.input.popup.set(InputPopupPanel::None);
    settle(&mut session);

    // With a script loaded the card shows the line after the editor's.
    let line = |text: &str| nanatype::app::script::LineView {
        text: text.into(),
        paragraph: false,
        state: Default::default(),
    };
    let mut view = nanatype::app::script::View {
        title: "t".into(),
        lines: vec![line("第一句"), line("第二句")],
        cursor: 0,
        sent: 0,
        loaded: true,
    };
    ui.input.script.set(Some(Arc::new(view.clone())));
    settle(&mut session);
    assert!(!shown(&session, "input-script-bar"));
    assert!(shown(&session, "input-card-script-skip"));
    click_keyed(&mut session, "input-card-script-skip");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::Skip)))
    );
    let pill_text = |session: &_| {
        keyed(session, "input-card-script-text")
            .label
            .clone()
            .unwrap_or_default()
    };
    assert_eq!(
        pill_text(&session),
        ui.tr("script-pill-next", &[("text", "第二句".into())])
    );
    view.cursor = 1;
    ui.input.script.set(Some(Arc::new(view.clone())));
    settle(&mut session);
    assert_eq!(pill_text(&session), ui.now_t("script-pill-last"));
    // "Fill in" waits until the editor holds something other than the line.
    assert!(keyed(&session, "input-card-script-fill").disabled);
    view.loaded = false;
    ui.input.script.set(Some(Arc::new(view)));
    settle(&mut session);
    assert_eq!(
        pill_text(&session),
        ui.tr("script-pill-next", &[("text", "第二句".into())])
    );
    assert!(!keyed(&session, "input-card-script-fill").disabled);
    click_keyed(&mut session, "input-card-script-fill");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::Fill)))
    );

    // The lyrics card carries transport buttons once a player is followed.
    let mut s = (*ui.chrome.settings.get_untracked()).clone();
    s.lyrics.enabled = true;
    ui.chrome.settings.set(Arc::new(s));
    settle(&mut session);
    assert!(shown(&session, "input-card-lyrics"));
    assert!(!shown(&session, "input-card-lyrics-play"));
    ui.media
        .lyrics
        .set(Arc::new(nanatype::app::lyrics::UiState {
            enabled: true,
            app_id: Some("player".into()),
            status: nanatype_lyrics::PlaybackState::Playing,
            track_label: "歌".into(),
            ..Default::default()
        }));
    settle(&mut session);
    if nanatype_lyrics::MEDIA_CONTROL_SUPPORTED {
        assert_eq!(
            keyed(&session, "input-card-lyrics-play").label.as_deref(),
            Some(ui.now_t("cards-lyrics-pause").as_str())
        );
        for (key, action) in [
            (
                "input-card-lyrics-prev",
                nanatype_lyrics::MediaControl::Previous,
            ),
            (
                "input-card-lyrics-play",
                nanatype_lyrics::MediaControl::TogglePlayPause,
            ),
            (
                "input-card-lyrics-next",
                nanatype_lyrics::MediaControl::Next,
            ),
        ] {
            click_keyed(&mut session, key);
            assert!(
                take_msgs(&mut session)
                    .into_iter()
                    .any(|m| matches!(m, Msg::Lyrics(LyricsMsg::Control(a)) if a == action)),
                "{key}"
            );
        }
    }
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
    ui.input.close_prompt_open.set(true);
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

    // Confirming resets remember; check it again before testing Quit.
    assert_eq!(keyed(&session, "input-close-remember").checked, Some(false));
    click_keyed(&mut session, "input-close-remember");
    click_keyed(&mut session, "input-close-quit");
    assert!(take_msgs(&mut session).into_iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::ConfirmClose {
            quit: true,
            remember: true
        })
    )));
}

fn script_shot(session: &mut RuntimeAgentSession, name: &str) {
    if let Some(dir) = std::env::var_os("NANA_SCRIPT_SHOTS") {
        session
            .screenshot_png(std::path::PathBuf::from(dir).join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn standalone_script_responsive_import() {
    use nanatype::app::script::Form;
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(true)
        .mount(400, 520, move || input::script_window(ui));
    ui.input.script_form.set(Some(Arc::new(Form {
        source: concat!(
            "晚上好，欢迎来到深夜电台。今晚，你那边下雨了吗？",
            "等等……刚才有位听众写来一封信。他说，今天搬进了新家。",
            "窗外正好有一棵桂花树。我们就从这封信读起吧。"
        )
        .into(),
        title: "深夜电台 · 听众来信".into(),
        revision: 1,
        ..Default::default()
    })));
    settle(&mut session);
    let check_layout = |session: &RuntimeAgentSession, key: &str, width: f32, height: f32| {
        let content = keyed(session, key).bounds;
        let footer = keyed(session, "input-script-footer").bounds;
        let cancel = keyed(session, "input-script-cancel").bounds;
        let start = keyed(session, "input-script-start").bounds;
        let tab = keyed(session, "input-script-tab-rules").bounds;
        assert!(content.height > 100.0 && content.y >= tab.y + tab.height);
        assert!(content.y + content.height <= footer.y);
        assert!(cancel.y == start.y && cancel.x + cancel.width <= start.x);
        assert!(start.x + start.width <= width && start.y + start.height <= height);
    };
    check_layout(&session, "input-script-source", 400., 520.);
    script_shot(&mut session, "source");
    click_keyed(&mut session, "input-script-tab-rules");
    check_layout(&session, "input-script-rules", 400., 520.);
    let last = keyed(&session, "input-script-rule-script-rule-long").bounds;
    assert!(last.y + last.height < keyed(&session, "input-script-footer").bounds.y);
    script_shot(&mut session, "rules");
    session.set_viewport(720, 520, 1.0).unwrap();
    settle(&mut session);
    script_shot(&mut session, "wide");
    let rules = keyed(&session, "input-script-rules").bounds;
    let preview = keyed(&session, "input-script-preview").bounds;
    assert!(rules.x + rules.width <= preview.x && preview.height > 100.);
    let b = keyed(&session, "input-script-row-script-rule-ellipsis").bounds;
    session
        .click_xy(b.x + b.width / 2., b.y + b.height / 2.)
        .unwrap();
    session.flush().unwrap();
    let now = session.document_mut().context_mut().animation_now() + Duration::from_millis(60);
    session.document_mut().context_mut().advance_animations(now);
    session.document_mut().sync_presentation_clock(now);
    session.flush().unwrap();
    script_shot(&mut session, "flash");
    let before = session.screenshot_rgba().unwrap().1;
    settle(&mut session);
    script_shot(&mut session, "changed");
    let after = session.screenshot_rgba().unwrap().1;
    // The fade stays inside the changed sentences, away from the window chrome.
    let row = keyed(&session, "input-script-preview-2").bounds;
    let sample = ((row.y as usize + 12) * 720 + (row.x + row.width) as usize - 20) * 4;
    assert_ne!(before[sample..sample + 3], after[sample..sample + 3]);
    assert_eq!(before[..720 * 36 * 4], after[..720 * 36 * 4]);
    assert!(ui.input.script_form.get().unwrap().rules.ellipsis);
    assert!(shown(&session, "input-script-preview-6"));
    session.set_viewport(320, 360, 1.0).unwrap();
    settle(&mut session);
    script_shot(&mut session, "small");
    click_keyed(&mut session, "input-script-tab-source");
    check_layout(&session, "input-script-source", 320., 360.);
    script_shot(&mut session, "small-source");
    click_keyed(&mut session, "input-script-tab-preview");
    check_layout(&session, "input-script-preview", 320., 360.);
    script_shot(&mut session, "preview-small");
    for locale in Locale::ALL {
        ui.chrome.locale.set(locale);
        settle(&mut session);
        click_keyed(&mut session, "input-script-tab-rules");
        check_layout(&session, "input-script-rules", 320., 360.);
        script_shot(&mut session, &format!("small-{locale:?}"));
    }
    click_keyed(&mut session, "input-script-rule-script-rule-ellipsis");
    assert!(!ui.input.script_form.get().unwrap().rules.ellipsis);
    ui.chrome.locale.set(Locale::ZhCn);
    session.set_viewport(400, 520, 1.5).unwrap();
    settle(&mut session);
    click_keyed(&mut session, "input-script-tab-rules");
    settle(&mut session);
    check_layout(&session, "input-script-rules", 400., 520.);
    script_shot(&mut session, "scaled");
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

    // The narrow window opens on the source tab.
    ui.input.script_form.set(Some(Arc::new(Form {
        source: "一。二！三？\n\n四。".into(),
        revision: 1,
        ..Default::default()
    })));
    settle(&mut session);
    assert!(shown(&session, "script-window-import"));
    click_keyed(&mut session, "input-script-tab-preview");
    for i in 0..4 {
        assert!(shown(&session, &format!("input-script-preview-{i}")));
    }
    ui.input.script_form.set(None);

    // Outline lists lines, hides read lines until expanded, and jumps on click.
    ui.input.script.set(Some(Arc::new(View {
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
    script_shot(&mut session, "reading");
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
fn every_icon_in_the_toolbar_and_footer_has_a_tooltip() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(960, 520, move || input::input_window(ui));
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

    // Narrow IM width (< 420px / < 560px) collapses titlebar and mode capsules to icons with tooltips.
    let mut locked_settings = compact_settings();
    locked_settings.overlays.display.lock = Lock::Locked;
    let compact_ui = Ui::new(
        Arc::new(locked_settings),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut compact_session = common::session()
        .themed(false)
        .mount(360, 380, move || input::input_window(compact_ui));
    settle(&mut compact_session);
    for key in [
        "input-chat-filter",
        "input-titlebar-pin",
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
        compact_session.hover_xy(10.0, 200.0).unwrap();
        settle(&mut compact_session);
    }
}

#[test]
fn mode_popup_shows_two_short_tabs_only() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    ui.input.popup.set(InputPopupPanel::Mode);
    let mut session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(360, 380, move || input::input_window(ui));
    settle(&mut session);
    for (key, label) in [
        ("input-mode-choice-compose", "逐句"),
        ("input-mode-choice-mirror", "镜像"),
    ] {
        assert_eq!(keyed(&session, key).label.as_deref(), Some(label));
    }
    // Script is a card of the card stack, not a mode.
    assert!(!shown(&session, "input-mode-choice-script"));
    assert!(!shown(&session, "input-mode-script-toggle"));
    let compose = keyed(&session, "input-mode-choice-compose").bounds;
    let mirror = keyed(&session, "input-mode-choice-mirror").bounds;
    assert!(compose.x + compose.width <= mirror.x);
    assert_eq!(compose.y, mirror.y);

    click_keyed(&mut session, "input-mode-choice-mirror");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    let settings = ui.chrome.settings.get_untracked();
    assert_eq!(settings.general.input_mode, InputMode::Mirror);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);
}

#[test]
fn quick_settings_open_full_settings_closes_popup_and_opens_settings() {
    for (width, height) in [(440_u32, 520_u32), (360_u32, 380_u32)] {
        let ui = Ui::new(
            Arc::new(compact_settings()),
            common::skin("nanatype.halo"),
            Locale::ZhCn,
        );
        ui.input.popup.set(InputPopupPanel::QuickSettings);
        let mut session =
            common::session()
                .themed(false)
                .locale(Locale::ZhCn)
                .mount(width, height, move || input::input_window(ui));
        settle(&mut session);

        assert!(
            shown(&session, "input-quick-open-settings"),
            "missing input-quick-open-settings at width {width}"
        );
        // The link sits in the help card at the bottom of the card: scroll
        // a short window down to it first.
        let card = keyed(&session, "input-overlay-quick-settings").bounds;
        session
            .scroll_by(
                card.x + card.width / 2.0,
                card.y + card.height / 2.0,
                0.0,
                -1000.0,
            )
            .unwrap();
        settle(&mut session);
        click_keyed(&mut session, "input-quick-open-settings");
        let msgs = common::apply_ui_msgs(ui, take_msgs(&mut session));
        assert_eq!(
            ui.input.popup.get_untracked(),
            InputPopupPanel::None,
            "popup did not close at width {width}"
        );
        assert!(
            msgs.iter().any(|m| matches!(
                m,
                Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None))
            )),
            "missing SetInputPopup(None) at width {width} (got {} messages)",
            msgs.len()
        );
        assert!(
            msgs.iter()
                .any(|m| matches!(m, Msg::Window(WindowMsg::OpenSettings))),
            "missing OpenSettings at width {width} (got {} messages)",
            msgs.len()
        );
    }
}

#[test]
fn anchored_popover_keeps_continuous_border_around_all_four_corners() {
    fn rgb_dist(a: [u8; 4], b: [u8; 4]) -> i32 {
        (a[0] as i32 - b[0] as i32).abs()
            + (a[1] as i32 - b[1] as i32).abs()
            + (a[2] as i32 - b[2] as i32).abs()
    }

    fn sample_physical(rgba: &[u8], w: u32, h: u32, lx: f32, ly: f32, scale: f32) -> [u8; 4] {
        let px = ((lx * scale).floor() as i32).clamp(0, w as i32 - 1) as u32;
        let py = ((ly * scale).floor() as i32).clamp(0, h as i32 - 1) as u32;
        common::pixel(rgba, w, px, py)
    }

    let r = nanatype::ui::kit::theme::RADIUS_MD;

    for dark in [false, true] {
        for scale in [1.0_f32, 2.0_f32] {
            let ui = Ui::new(
                Arc::new(compact_settings()),
                common::skin("nanatype.halo"),
                Locale::ZhCn,
            );
            ui.chrome.chrome_dark.set(dark);
            ui.input.popup.set(InputPopupPanel::QuickSettings);
            let mut session = common::session()
                .themed(dark)
                .locale(Locale::ZhCn)
                .scale(scale)
                .mount(INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, move || {
                    input::input_window(ui)
                });
            settle(&mut session);

            let content = keyed(&session, "input-overlay-quick-settings").bounds;
            let (ox, oy, ow, oh) = (
                content.x - 1.0,
                content.y - 1.0,
                content.width + 2.0,
                content.height + 2.0,
            );
            let (size, rgba) = session.screenshot_rgba().unwrap();

            let top_interior = sample_physical(
                &rgba,
                size.width,
                size.height,
                ox + ow * 0.5,
                oy + 8.0,
                scale,
            );
            let bot_interior = sample_physical(
                &rgba,
                size.width,
                size.height,
                ox + ow * 0.5,
                oy + oh - 8.0,
                scale,
            );

            // Best border-colored pixel on the straight top and bottom edges.
            let straight_top_border = (0..=8)
                .map(|step| {
                    let y = oy + (step as f32) * 0.2;
                    sample_physical(&rgba, size.width, size.height, ox + ow * 0.5, y, scale)
                })
                .max_by_key(|&px| rgb_dist(px, top_interior))
                .unwrap();
            let straight_bot_border = (0..=8)
                .map(|step| {
                    let y = oy + oh - (step as f32) * 0.2;
                    sample_physical(&rgba, size.width, size.height, ox + ow * 0.5, y, scale)
                })
                .max_by_key(|&px| rgb_dist(px, bot_interior))
                .unwrap();

            assert!(
                rgb_dist(straight_top_border, top_interior) >= 12
                    && rgb_dist(straight_bot_border, bot_interior) >= 12,
                "expected visible straight-edge border in dark={dark} scale={scale}: top={straight_top_border:?}/{top_interior:?}, bot={straight_bot_border:?}/{bot_interior:?}"
            );

            let corners = [
                (
                    "top-left",
                    ox + r,
                    oy + r,
                    -1.0_f32,
                    -1.0_f32,
                    top_interior,
                    straight_top_border,
                ),
                (
                    "top-right",
                    ox + ow - r,
                    oy + r,
                    1.0_f32,
                    -1.0_f32,
                    top_interior,
                    straight_top_border,
                ),
                (
                    "bottom-left",
                    ox + r,
                    oy + oh - r,
                    -1.0_f32,
                    1.0_f32,
                    bot_interior,
                    straight_bot_border,
                ),
                (
                    "bottom-right",
                    ox + ow - r,
                    oy + oh - r,
                    1.0_f32,
                    1.0_f32,
                    bot_interior,
                    straight_bot_border,
                ),
            ];
            for (name, cx, cy, sign_x, sign_y, interior, edge_border) in corners {
                let x0 = cx.min(cx + sign_x * r);
                let x1 = cx.max(cx + sign_x * r);
                let y0 = cy.min(cy + sign_y * r);
                let y1 = cy.max(cy + sign_y * r);
                let px_min = ((x0 * scale).floor() as i32).clamp(0, size.width as i32 - 1) as u32;
                let px_max = ((x1 * scale).ceil() as i32).clamp(0, size.width as i32 - 1) as u32;
                let py_min = ((y0 * scale).floor() as i32).clamp(0, size.height as i32 - 1) as u32;
                let py_max = ((y1 * scale).ceil() as i32).clamp(0, size.height as i32 - 1) as u32;

                let mut arc_pixels = Vec::new();
                for py in py_min..=py_max {
                    for px in px_min..=px_max {
                        let lx = (px as f32 + 0.5) / scale;
                        let ly = (py as f32 + 0.5) / scale;
                        let dx = (lx - cx) * sign_x;
                        let dy = (ly - cy) * sign_y;
                        if dx <= 0.0 || dy <= 0.0 {
                            continue;
                        }
                        let ratio = dx.min(dy) / dx.max(dy);
                        if ratio < 0.577 {
                            continue;
                        }
                        let dist = (dx * dx + dy * dy).sqrt();
                        if (r - 0.85..=r - 0.15).contains(&dist) {
                            arc_pixels.push(common::pixel(&rgba, size.width, px, py));
                        }
                    }
                }
                assert!(
                    !arc_pixels.is_empty(),
                    "no arc pixels sampled for {name} (dark={dark} scale={scale})"
                );

                let best_arc_px = arc_pixels
                    .into_iter()
                    .min_by_key(|&px| rgb_dist(px, edge_border))
                    .unwrap();

                let to_edge = rgb_dist(best_arc_px, edge_border);
                let to_fill = rgb_dist(best_arc_px, interior);
                assert!(
                    to_edge < to_fill && to_fill >= rgb_dist(edge_border, interior) / 2,
                    "corner {name} missing border stroke (dark={dark} scale={scale}): arc={best_arc_px:?}, edge={edge_border:?}, fill={interior:?}"
                );
            }
        }
    }
}

#[test]
fn close_dialog_remember_resets_after_cancel() {
    let mut s = compact_settings();
    s.general.onboarding_done = true;
    let ui = Ui::new(Arc::new(s), common::skin("nanatype.halo"), Locale::ZhCn);
    ui.input.close_prompt_open.set(true);

    let mut session = common::session().themed(false).mount(
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move || input::input_window(ui),
    );
    settle(&mut session);

    click_keyed(&mut session, "input-close-remember");
    settle(&mut session);
    assert_eq!(keyed(&session, "input-close-remember").checked, Some(true));

    click_keyed(&mut session, "input-close-cancel");
    settle(&mut session);
    ui.input.close_prompt_open.set(true);
    settle(&mut session);
    assert_eq!(
        keyed(&session, "input-close-remember").checked,
        Some(false),
        "remember checkbox must reset after cancelling close dialog"
    );
}

#[test]
fn anchored_popovers_keep_outer_window_margin() {
    let panels = [
        InputPopupPanel::Output,
        InputPopupPanel::History,
        InputPopupPanel::Danmaku,
        InputPopupPanel::Lyrics,
        InputPopupPanel::Script,
        InputPopupPanel::Appearance,
        InputPopupPanel::QuickSettings,
        InputPopupPanel::ChatFilter,
        InputPopupPanel::Stickers,
        InputPopupPanel::Phrases,
        InputPopupPanel::Effects,
        InputPopupPanel::VoiceOptions,
        InputPopupPanel::Color,
        InputPopupPanel::Size,
        InputPopupPanel::MoreTools,
        InputPopupPanel::Mode,
        InputPopupPanel::Character,
    ];

    for (w, h) in [(480u32, 560u32), (360u32, 380u32)] {
        // These panels open from cards that are present while their features
        // are in use.
        let mut settings = compact_settings();
        settings.history.chat.separate = true;
        settings.lyrics.enabled = true;
        settings.general.script = true;
        let ui = Ui::new(
            Arc::new(settings),
            common::skin("nanatype.halo"),
            Locale::ZhCn,
        );
        let mut session = common::session()
            .themed(false)
            .mount(w, h, move || input::input_window(ui));
        settle(&mut session);

        for panel in panels {
            ui.input.popup.set(InputPopupPanel::None);
            settle(&mut session);
            for _ in 0..3 {
                session.flush().unwrap();
            }
            ui.input.popup.set(panel);
            settle(&mut session);
            for _ in 0..3 {
                session.flush().unwrap();
            }
            let inner = session
                .accessibility_dump()
                .into_iter()
                .find(|n| {
                    n.agent_path
                        .as_deref()
                        .is_some_and(|p| p.rsplit('/').next() == Some("input-popover-inner"))
                        && n.bounds.width > 0.0
                        && n.bounds.height > 0.0
                })
                .unwrap_or_else(|| {
                    panic!("{w}x{h} {panel:?}: missing visible input-popover-inner")
                });
            let b = inner.bounds;
            let card = (b.x - 1.0, b.y - 1.0, b.width + 2.0, b.height + 2.0);
            assert!(
                card.0 >= 7.5
                    && card.1 >= 7.5
                    && card.0 + card.2 <= w as f32 - 7.5
                    && card.1 + card.3 <= h as f32 - 7.5,
                "{w}x{h} {panel:?} touched or crossed viewport margin: {card:?}"
            );
        }
    }

    // 1. No invisible 8px click dead-zone outside visible popover card: clicking 4px outside
    //    the card must dismiss the popover cleanly.
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session()
        .themed(false)
        .mount(480, 560, move || input::input_window(ui));
    settle(&mut session);
    ui.input.popup.set(InputPopupPanel::QuickSettings);
    settle(&mut session);
    for _ in 0..3 {
        session.flush().unwrap();
    }
    let qs_inner = keyed(&session, "input-popover-inner").bounds;
    let qs_left = qs_inner.x - 1.0;
    assert!(
        qs_left >= 8.0,
        "expected QuickSettings left >= 8.0: {qs_inner:?}"
    );
    session.click_xy(qs_left - 4.0, qs_inner.y + 10.0).unwrap();
    settle(&mut session);
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(
        ui.input.popup.get_untracked(),
        InputPopupPanel::None,
        "clicking 4px outside visible card must dismiss popover (no transparent dead-zone)"
    );

    // 2. Non-clamped Start-aligned popover stays flush with trigger x (no 8px inward shift).
    let ui_wide = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut wide = common::session()
        .themed(false)
        .mount(960, 520, move || input::input_window(ui_wide));
    settle(&mut wide);
    click_keyed(&mut wide, "input-tb-voice-options");
    common::apply_ui_msgs(ui_wide, take_msgs(&mut wide));
    settle(&mut wide);
    settle(&mut wide);
    assert_eq!(
        ui_wide.input.popup.get_untracked(),
        InputPopupPanel::VoiceOptions
    );
    let trig = keyed(&wide, "input-tb-voice-options").bounds;
    let voice_inner = keyed(&wide, "input-popover-inner").bounds;
    let voice_x = voice_inner.x - 1.0;
    let voice_bottom = voice_inner.y - 1.0 + voice_inner.height + 2.0;
    assert!(
        (voice_x - trig.x).abs() <= 1.0,
        "unclamped popover must align with trigger x: surface_x={voice_x}, trig={trig:?}"
    );
    assert!(
        (trig.y - voice_bottom - 6.0).abs() <= 1.0,
        "unclamped popover must keep 6px gap above trigger: bottom={voice_bottom}, trig={trig:?}"
    );
}

#[test]
fn popup_source_buttons_stay_active_while_open() {
    for (w, h, triggers) in [
        (
            960u32,
            520u32,
            vec![
                ("input-status-output", InputPopupPanel::Output, false),
                (
                    "input-status-appearance",
                    InputPopupPanel::Appearance,
                    false,
                ),
                (
                    "input-status-settings",
                    InputPopupPanel::QuickSettings,
                    false,
                ),
                ("input-chat-filter", InputPopupPanel::ChatFilter, true),
                ("input-tb-stickers", InputPopupPanel::Stickers, true),
                ("input-tb-phrases", InputPopupPanel::Phrases, true),
                ("input-tb-effects", InputPopupPanel::Effects, true),
                (
                    "input-tb-voice-options",
                    InputPopupPanel::VoiceOptions,
                    true,
                ),
                ("input-tb-color", InputPopupPanel::Color, true),
                ("input-status-mode", InputPopupPanel::Mode, false),
                ("input-character-picker", InputPopupPanel::Character, false),
            ],
        ),
        (
            360u32,
            380u32,
            vec![
                ("input-status-output", InputPopupPanel::Output, true),
                ("input-status-appearance", InputPopupPanel::Appearance, true),
                (
                    "input-status-settings",
                    InputPopupPanel::QuickSettings,
                    true,
                ),
                ("input-chat-filter", InputPopupPanel::ChatFilter, true),
                ("input-tb-stickers", InputPopupPanel::Stickers, true),
                ("input-tb-more", InputPopupPanel::MoreTools, true),
                ("input-status-mode", InputPopupPanel::Mode, false),
                ("input-character-picker", InputPopupPanel::Character, true),
            ],
        ),
    ] {
        let ui = Ui::new(
            Arc::new(compact_settings()),
            common::skin("nanatype.halo"),
            Locale::ZhCn,
        );
        let mut session = common::session()
            .themed(false)
            .mount(w, h, move || input::input_window(ui));
        settle(&mut session);

        for (key, expected, is_icon_button) in triggers {
            ui.input.popup.set(InputPopupPanel::None);
            settle(&mut session);
            assert_eq!(
                keyed(&session, key).expanded,
                Some(false),
                "{w}x{h} {key}: expected expanded=false before open"
            );

            click_keyed(&mut session, key);
            common::apply_ui_msgs(ui, take_msgs(&mut session));
            settle(&mut session);
            assert_eq!(
                ui.input.popup.get_untracked(),
                expected,
                "{w}x{h} {key}: expected {expected:?} after click"
            );

            // Move pointer to neutral area without clicking; active state must persist.
            session
                .pointer_event(nana_ui::PointerPhase::Move, 1.0, 200.0, -1, 0)
                .unwrap();
            settle(&mut session);

            let node = keyed(&session, key);
            assert_eq!(
                node.expanded,
                Some(true),
                "{w}x{h} {key}: source button must keep expanded=true while {expected:?} is open"
            );
            if is_icon_button {
                assert_eq!(
                    node.selected,
                    Some(true),
                    "{w}x{h} {key}: IconButton trigger must keep selected=true while {expected:?} is open"
                );
            }

            // Close popup and verify active state clears.
            ui.input.popup.set(InputPopupPanel::None);
            settle(&mut session);
            let closed = keyed(&session, key);
            assert_eq!(
                closed.expanded,
                Some(false),
                "{w}x{h} {key}: source button should clear expanded=false after close"
            );
            if is_icon_button {
                assert_eq!(
                    closed.selected,
                    Some(false),
                    "{w}x{h} {key}: IconButton trigger should clear selected=false after close"
                );
            }
        }
    }
}

#[test]
fn anchored_popovers_adapt_height_to_content_and_clamp_tall_panels() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session = common::session().themed(false).mount(
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move || input::input_window(ui),
    );
    settle(&mut session);

    ui.input.popup.set(InputPopupPanel::VoiceOptions);
    settle(&mut session);
    settle(&mut session);
    let voice_h = keyed(&session, "input-popover-inner").bounds.height;
    assert!(
        (40.0..=160.0).contains(&voice_h)
            && voice_h < InputPopupPanel::VoiceOptions.size().1 - 40.0,
        "VoiceOptions should hug compact content under 240px max_height, got {voice_h}"
    );

    ui.input.popup.set(InputPopupPanel::Character);
    settle(&mut session);
    settle(&mut session);
    let single_char_h = keyed(&session, "input-popover-inner").bounds.height;
    assert!(
        (80.0..220.0).contains(&single_char_h),
        "Single-character Character popover should hug content compactly, got {single_char_h}"
    );

    // On a shorter viewport, tall panels clamp to available vertical room and scroll.
    session.set_viewport(640, 420, 1.0).unwrap();
    settle(&mut session);
    ui.input.popup.set(InputPopupPanel::Output);
    settle(&mut session);
    settle(&mut session);
    let output_h = keyed(&session, "input-popover-inner").bounds.height;
    assert!(
        // Windows' interface font has taller lines.
        (240.0..=320.0).contains(&output_h) && output_h < InputPopupPanel::Output.size().1,
        "Output popover should hug its output-only content, got {output_h}"
    );

    // Adding more characters lets the same Character popover grow up to its max_height.
    let mut multi = compact_settings();
    for i in 2..=6 {
        multi.general.characters.push(nanatype_settings::Character {
            name: format!("Char {i}"),
            ..Default::default()
        });
    }
    let ui_multi = Ui::new(Arc::new(multi), common::skin("nanatype.halo"), Locale::ZhCn);
    let mut multi_session = common::session().themed(false).mount(
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move || input::input_window(ui_multi),
    );
    settle(&mut multi_session);
    ui_multi.input.popup.set(InputPopupPanel::Character);
    settle(&mut multi_session);
    settle(&mut multi_session);
    let multi_char_h = keyed(&multi_session, "input-popover-inner").bounds.height;
    let first = keyed(&multi_session, "input-character-choice-0").bounds;
    let second = keyed(&multi_session, "input-character-choice-1").bounds;
    let rename = keyed(&multi_session, "input-character-rename-1").bounds;
    assert!((first.x - second.x).abs() < 1.0 && second.y >= first.y + first.height);
    assert!(second.x + second.width <= rename.x && second.width > 0.0);
    assert!((second.y + second.height / 2.0 - rename.y - rename.height / 2.0).abs() < 1.0);
    assert!(
        multi_char_h > single_char_h + 40.0
            && multi_char_h <= InputPopupPanel::Character.size().1 + 1.0,
        "Multi-character popover ({multi_char_h}) should grow beyond single-character ({single_char_h}) up to max_height"
    );
    click_keyed(&mut multi_session, "input-character-choice-1");
    assert!(
        take_msgs(&mut multi_session)
            .into_iter()
            .any(|m| matches!(m, Msg::Hotkey(nanatype::msg::GlobalAction::Character(1))))
    );
    click_keyed(&mut multi_session, "input-character-rename-1");
    settle(&mut multi_session);
    let editor = keyed(&multi_session, "input-character-speaker-1");
    assert!(multi_session.click_node(editor.id).unwrap());
    multi_session.type_text("Miku").unwrap();
    let msgs = take_msgs(&mut multi_session);
    assert!(!msgs.iter().any(|m| matches!(m, Msg::Hotkey(_))));
    let mut updated = ui_multi.chrome.settings.get_untracked().as_ref().clone();
    for msg in msgs {
        if let Msg::Settings(edit) = msg {
            common::apply_test_settings_msg(&mut updated, edit);
        }
    }
    assert_eq!(updated.general.character, 0);
    assert!(updated.general.characters[1].name.contains("Miku"));
    ui_multi.chrome.settings.set(Arc::new(updated));
    settle(&mut multi_session);
    let done = keyed(&multi_session, "input-character-rename-done-1").bounds;
    let card = keyed(&multi_session, "input-overlay-character").bounds;
    assert!(
        done.x + done.width <= card.x + card.width && done.y + done.height <= card.y + card.height,
        "{done:?} outside {card:?}"
    );
    click_keyed(&mut multi_session, "input-character-rename-done-1");
    settle(&mut multi_session);
    assert!(shown(&multi_session, "input-character-choice-1"));
}

#[test]
fn input_composer_card_focus_uses_neutral_border() {
    let ui = Ui::new(
        Arc::new(compact_settings()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let (mut session, (_, (editor, _))) = common::session()
        .themed(false)
        .locale(Locale::ZhCn)
        .mount_output(INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32, move || {
            input::input_window(ui)
        });
    settle(&mut session);

    let doc = session.document().document();
    let card_id =
        nana_ui::runtime::StableNodeId::new(keyed(&session, "input-composer-card").id).unwrap();
    assert_eq!(
        session
            .document()
            .context()
            .world()
            .node_style(card_id)
            .unwrap()
            .border_role(),
        Some(nana_ui_core::SemanticColorRole::BorderSoft)
    );

    assert!(
        session
            .document_mut()
            .context_mut()
            .focus_node(doc, editor.stable_id())
            .unwrap()
    );
    settle(&mut session);

    let focused_border = session
        .document()
        .context()
        .world()
        .node_style(card_id)
        .unwrap()
        .border_role();
    assert_eq!(
        focused_border,
        Some(nana_ui_core::SemanticColorRole::BorderStrong)
    );
    assert_ne!(
        focused_border,
        Some(nana_ui_core::SemanticColorRole::Accent)
    );
    assert_ne!(
        focused_border,
        Some(nana_ui_core::SemanticColorRole::FocusBorder)
    );
}

/// A labeled card capsule's button sits inside the capsule's hairline:
/// 28 tall less a pixel each side. The small button's theme floor (28) used
/// to outgrow that, and its hover fill ran over the capsule's border.
#[test]
fn card_capsule_button_stays_inside_its_border() {
    let mut settings = compact_settings();
    settings.lyrics.enabled = true;
    let ui = Ui::new(
        Arc::new(settings),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    for themed in [false, true] {
        let mut session = common::session()
            .themed(themed)
            .mount(640, 380, move || input::input_window(ui));
        settle(&mut session);
        let button = keyed(&session, "input-card-lyrics").bounds;
        assert_eq!(button.height, 26.0, "themed = {themed}");
    }
}

#[test]
fn history_and_danmaku_cards_own_their_window_controls() {
    let mut settings = compact_settings();
    settings.overlays.history.visible = false;
    settings.history.chat.separate = true;
    settings.overlays.danmaku.visible = false;
    let ui = Ui::new(
        Arc::new(settings),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(480, 560, move || input::input_window(ui));
    settle(&mut session);

    // Hidden windows keep their cards: the card is the way back to them.
    assert!(shown(&session, "input-card-history"));
    assert!(shown(&session, "input-card-danmaku"));

    click_keyed(&mut session, "input-card-history");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::History);
    assert!(shown(&session, "input-overlay-history"));
    for key in [
        "input-history-card-window",
        "input-history-card-output",
        "input-history-card-lock",
        "input-history-card-avatar",
        "input-history-card-name",
        "input-history-card-time",
        "input-history-card-clear",
        "input-history-open-settings",
    ] {
        assert!(shown(&session, key), "missing {key}");
    }
    assert!(keyed(&session, "input-history-card-clear").disabled);

    click_keyed(&mut session, "input-history-card-window");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert!(ui.chrome.settings.with(|s| s.overlays.history.visible));
    assert!(shown(&session, "input-card-history"));

    // The clear action is armed first and only confirms through the danger button.
    ui.history
        .rows_raw
        .set(Arc::new(vec![Arc::new(nanatype_core::HistoryRow {
            key: 1,
            item: nanatype_model::HistoryItem {
                source: nanatype_model::SourceId::local(),
                kind: nanatype_model::SourceKind::Typewriter,
                line: None,
                author: "Nana".into(),
                avatar: None,
                doc: nanatype_model::Document::plain("hello"),
                at: 0,
                uid: None,
                reply: None,
                event: None,
            },
            reveal: None,
        })]));
    settle(&mut session);
    assert!(!keyed(&session, "input-history-card-clear").disabled);
    click_keyed(&mut session, "input-history-card-clear");
    assert!(
        !take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Core(nanatype_core::Cmd::ClearHistory)))
    );
    click_keyed(&mut session, "confirm-danger");
    assert!(
        take_msgs(&mut session)
            .into_iter()
            .any(|m| matches!(m, Msg::Core(nanatype_core::Cmd::ClearHistory)))
    );

    ui.input.popup.set(InputPopupPanel::None);
    settle(&mut session);
    click_keyed(&mut session, "input-card-danmaku");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    settle(&mut session);
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Danmaku);
    assert!(shown(&session, "input-overlay-danmaku"));
    for key in [
        "input-danmaku-card-window",
        "input-danmaku-card-output",
        "input-danmaku-card-lock",
        "input-danmaku-card-clear",
        "input-danmaku-open-settings",
    ] {
        assert!(shown(&session, key), "missing {key}");
    }
    assert!(keyed(&session, "input-danmaku-card-clear").disabled);

    click_keyed(&mut session, "input-danmaku-card-window");
    let msgs = take_msgs(&mut session);
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Settings(nanatype::msg::SettingsMsg::SetOverlayVisible {
            target: OverlayId::Danmaku,
            visible: true
        })
    )));
    assert!(!msgs.iter().any(|m| matches!(
        m,
        Msg::Settings(nanatype::msg::SettingsMsg::SetDanmakuSeparateAndVisible(_))
    )));
    common::apply_ui_msgs(ui, msgs);
    settle(&mut session);
    assert!(ui.chrome.settings.with(|s| s.history.chat.separate));
    assert!(ui.chrome.settings.with(|s| s.overlays.danmaku.visible));
    assert!(shown(&session, "input-card-danmaku"));

    click_keyed(&mut session, "input-danmaku-open-settings");
    common::apply_ui_msgs(ui, take_msgs(&mut session));
    assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);
    assert_eq!(
        ui.settings_ui.route.get_untracked(),
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History)
    );

    // Removing the separate component closes its card and invalidates the panel.
    ui.chrome
        .settings
        .update(|s| Arc::make_mut(s).history.chat.separate = false);
    settle(&mut session);
    assert!(!shown(&session, "input-card-danmaku"));
    assert_eq!(
        nanatype::ui::effective_input_popup(ui),
        InputPopupPanel::None
    );
}
