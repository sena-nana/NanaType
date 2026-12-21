//! Strict offscreen rendering + simulated interactive review across all
//! redesigned NanaType flows (Journeys A–E).
//!
//! When `NANATYPE_REVIEW_DUMP_DIR` is set, every reviewed state renders and
//! saves a PNG screenshot (`review_*.png`) so visual regressions can be inspected.

mod common;

use std::sync::Arc;

use nana_ui::runtime::view::Mount;
use nana_ui_devtools::agent::{AccessibilityDumpNode, AgentSession, RuntimeAgentSession};
use nanatype::app::script::{LineView, View as ScriptView};
use nanatype::i18n::Locale;
use nanatype::msg::{ChatMsg, Msg, ScriptMsg, WindowMsg};
use nanatype::ui::{
    self, InputPopupPanel, Ui, input,
    settings::{self, LookPlaybackTab, SettingsRoute, StreamTab},
};
use nanatype::windows::{AppWindow, INPUT_MIN, INPUT_SIZE, SCRIPT_SIZE, TRAY_HINT_SIZE};
use nanatype_core::{DisplayView, HistoryRow, script::LineState};
use nanatype_model::{
    ChatRef, ChatUser, Document, Entrance, EntranceKind, HistoryItem, SourceId, SourceKind,
};
use nanatype_settings::{InputMode, Lock, ONBOARDING_STEPS, Settings};

const DUMP_ENV: &str = "NANATYPE_REVIEW_DUMP_DIR";

use common::{compact_settings, settle};

struct ReviewSession {
    ui: Ui,
    session: RuntimeAgentSession,
    registry: nanatype_skin::SkinRegistry,
    width: u32,
    height: u32,
    scale: f32,
}

impl ReviewSession {
    fn new<V: Mount>(
        locale: Locale,
        dark: bool,
        scale: f32,
        mut settings: Settings,
        width: u32,
        height: u32,
        mount: impl FnOnce(Ui) -> V,
    ) -> Self {
        let registry = common::registry();
        settings.general.locale = Some(locale.tag().to_owned());
        let skin = registry
            .load(&settings.skin.id)
            .unwrap_or_else(|_| registry.load(nanatype_skin::DEFAULT_SKIN).unwrap())
            .skin;
        let ui = Ui::new(Arc::new(settings), skin, locale);
        ui.chrome.chrome_dark.set(dark);
        ui.media
            .skins
            .set(Arc::new(ui::skin_rows(&registry, locale)));
        let mut session = common::session()
            .themed(dark)
            .locale(locale)
            .scale(scale)
            .mount(width, height, move || mount(ui));
        settle(&mut session);
        Self {
            ui,
            session,
            registry,
            width,
            height,
            scale,
        }
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.session
            .set_viewport(width, height, self.scale)
            .unwrap();
        settle(&mut self.session);
    }

    fn sync_popup_viewport(&mut self) {
        settle(&mut self.session);
    }

    fn capture(&mut self, name: &str) {
        settle(&mut self.session);
        let (size, rgba) = self.session.screenshot_rgba().unwrap();
        assert!(
            size.width > 0 && size.height > 0 && !rgba.is_empty(),
            "{name}: rendered empty screenshot"
        );
        if let Ok(dir) = std::env::var(DUMP_ENV) {
            std::fs::create_dir_all(&dir).unwrap();
            let path = std::path::Path::new(&dir).join(format!("{name}.png"));
            image::save_buffer(
                path,
                &rgba,
                size.width,
                size.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }

    fn maybe_keyed(&self, key: &str) -> Option<AccessibilityDumpNode> {
        common::maybe_keyed(&self.session, key)
    }

    fn keyed(&self, key: &str) -> AccessibilityDumpNode {
        common::keyed(&self.session, key)
    }

    fn click_node(&mut self, node: &AccessibilityDumpNode) {
        let b = &node.bounds;
        assert!(
            b.width > 0.0 && b.height > 0.0,
            "zero-sized target node: {node:?}"
        );
        common::click_node(&mut self.session, node);
    }

    fn click_keyed(&mut self, key: &str) {
        settle(&mut self.session);
        let node = self.keyed(key);
        self.click_node(&node);
    }

    fn messages(&mut self) -> Vec<Msg> {
        common::take_msgs(&mut self.session)
    }

    fn apply_edits(&mut self) -> Vec<Msg> {
        common::apply_edits_and_sync(self.ui, &self.registry, &mut self.session)
    }

    fn assert_in_viewport(&self, key: &str) {
        let b = self.keyed(key).bounds;
        let eps = 1.0 / self.scale + 0.5;
        assert!(
            b.width > 0.0
                && b.height > 0.0
                && b.x >= -eps
                && b.y >= -eps
                && b.x + b.width <= self.width as f32 + eps
                && b.y + b.height <= self.height as f32 + eps,
            "{key} out of {}x{} viewport: {b:?}",
            self.width,
            self.height
        );
    }
}

#[test]
fn journey_a_in_input_onboarding_coach_and_slim_workbench() {
    // Fresh launch with onboarding_done = false renders interactive coach strip right inside Input.
    let (ow, oh) = (INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32);
    let mut coach = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        Settings::default(),
        ow,
        oh,
        input::input_window,
    );
    coach.assert_in_viewport("input-onboarding");
    coach.assert_in_viewport("input-toolbar");
    coach.assert_in_viewport("input-editor-frame");
    coach.assert_in_viewport("input-actions");
    coach.capture("review_onboarding_in_input_step1_light");

    assert!(coach.maybe_keyed("onboard-fill-sample-btn").is_none());

    coach.click_keyed("onboard-next-button");
    coach.apply_edits();
    assert_eq!(coach.ui.onboarding.step.get_untracked(), 1);
    coach.capture("review_onboarding_in_input_step2_light");

    // Clicking the real bottom `外观` capsule opens Appearance without dismissing the coach strip.
    coach.click_keyed("input-status-appearance");
    coach.apply_edits();
    assert_eq!(
        coach.ui.input.popup.get_untracked(),
        InputPopupPanel::Appearance
    );
    assert!(coach.maybe_keyed("input-onboarding-hidden").is_some());
    coach.click_keyed("input-status-appearance");
    coach.apply_edits();
    assert_eq!(coach.ui.input.popup.get_untracked(), InputPopupPanel::None);
    assert!(coach.maybe_keyed("input-onboarding").is_some());

    coach.click_keyed("onboard-next-button");
    coach.apply_edits();
    assert_eq!(coach.ui.onboarding.step.get_untracked(), 2);
    coach.capture("review_onboarding_in_input_step3_light");

    let mut step4_dark_settings = Settings::default();
    step4_dark_settings.general.onboarding_step = 4;
    let mut coach_dark = ReviewSession::new(
        Locale::ZhCn,
        true,
        1.0,
        step4_dark_settings,
        ow,
        oh,
        input::input_window,
    );
    coach_dark.assert_in_viewport("input-onboarding");
    coach_dark.assert_in_viewport("input-toolbar");
    coach_dark.assert_in_viewport("input-actions");
    coach_dark.capture("review_onboarding_in_input_step4_dark");

    coach.click_keyed("onboard-next-button");
    coach.apply_edits();
    assert_eq!(ONBOARDING_STEPS, 5);
    assert_eq!(coach.ui.onboarding.step.get_untracked(), 3);
    coach.assert_in_viewport("input-card-add");
    coach.capture("review_onboarding_in_input_step4_cards_light");
    coach.click_keyed("onboard-next-button");
    coach.apply_edits();
    assert_eq!(coach.ui.onboarding.step.get_untracked(), 4);
    coach.click_keyed("onboard-next-button");
    coach.apply_edits();
    assert!(
        coach
            .ui
            .chrome
            .settings
            .with_untracked(|s| s.general.onboarding_done)
    );
    assert_eq!(ui::effective_input_popup(coach.ui), InputPopupPanel::None);

    // Slim Input Workbench (440x520 default, Light)
    let mut wb = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        compact_settings(),
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    wb.assert_in_viewport("input-title-bar");
    wb.assert_in_viewport("input-composer-card");
    wb.assert_in_viewport("input-toolbar");
    wb.assert_in_viewport("input-actions");
    wb.capture("review_workbench_idle_light");

    // Dark + 1.5x DPI + min size 360x380
    let mut dark_wb = ReviewSession::new(
        Locale::ZhCn,
        true,
        1.5,
        compact_settings(),
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    dark_wb.capture("review_workbench_idle_dark_150");
    dark_wb.resize(INPUT_MIN.0 as u32, INPUT_MIN.1 as u32);
    dark_wb.assert_in_viewport("input-title-bar");
    dark_wb.assert_in_viewport("input-toolbar");
    dark_wb.assert_in_viewport("input-actions");
    dark_wb.capture("review_workbench_min_360x380_dark");

    for (locale, name) in [
        (Locale::EnUs, "review_workbench_idle_en"),
        (Locale::JaJp, "review_workbench_idle_ja"),
    ] {
        let mut loc_r = ReviewSession::new(
            locale,
            false,
            1.0,
            compact_settings(),
            INPUT_SIZE.0 as u32,
            INPUT_SIZE.1 as u32,
            input::input_window,
        );
        loc_r.assert_in_viewport("input-toolbar");
        loc_r.assert_in_viewport("input-actions");
        loc_r.capture(name);
    }
}

#[test]
fn journey_b_floating_popups_and_appearance_cards() {
    let mut s = compact_settings();
    s.overlays.display.visible = true;
    let mut r = ReviewSession::new(Locale::ZhCn, false, 1.0, s.clone(), 680, 560, |ui| {
        input::input_window(ui)
    });

    // 1. Live Output popup
    r.ui.input.popup.set(InputPopupPanel::Output);
    r.sync_popup_viewport();
    for key in [
        "input-output-spout-toggle",
        "input-output-display-toggle",
        "input-output-obs-row",
        "input-output-open-settings",
        "input-win-lock-toggle",
        "input-win-reset-positions",
    ] {
        r.assert_in_viewport(key);
    }
    r.capture("review_popup_output_light");

    // 2. History card, then the appearance popup (Light & Dark)
    r.ui.input.popup.set(InputPopupPanel::History);
    r.sync_popup_viewport();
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
        r.assert_in_viewport(key);
    }
    r.capture("review_popup_history_light");

    r.ui.chrome
        .settings
        .update(|s| Arc::make_mut(s).history.chat.separate = true);
    r.ui.input.popup.set(InputPopupPanel::Danmaku);
    r.sync_popup_viewport();
    for key in [
        "input-danmaku-card-window",
        "input-danmaku-card-output",
        "input-danmaku-card-lock",
        "input-danmaku-card-clear",
        "input-danmaku-open-settings",
    ] {
        r.assert_in_viewport(key);
    }
    r.capture("review_popup_danmaku_light");
    r.ui.chrome
        .settings
        .update(|s| Arc::make_mut(s).history.chat.separate = false);

    r.ui.input.popup.set(InputPopupPanel::Appearance);
    r.sync_popup_viewport();
    let halo_thumb = r.keyed("input-skin-choice-nanatype.halo").bounds;
    assert!(
        halo_thumb.width >= 140.0 && halo_thumb.height >= 84.0,
        "expected real skin thumbnail card (not pill), got {halo_thumb:?}"
    );
    r.capture("review_popup_appearance_light");

    let mut app_dark = ReviewSession::new(Locale::ZhCn, true, 1.0, s.clone(), 680, 560, |ui| {
        ui.input.popup.set(InputPopupPanel::Appearance);
        input::input_window(ui)
    });
    app_dark.capture("review_popup_appearance_dark");

    // 3. Character & Mode popups
    r.ui.input.popup.set(InputPopupPanel::Character);
    r.sync_popup_viewport();
    r.assert_in_viewport("input-character-choice-0");
    r.assert_in_viewport("input-character-rename");
    r.capture("review_popup_character_light");

    r.ui.input.popup.set(InputPopupPanel::Mode);
    r.sync_popup_viewport();
    r.assert_in_viewport("input-mode-choice-compose");
    r.assert_in_viewport("input-mode-choice-mirror");
    r.capture("review_popup_mode_light");

    // 4. Quick Settings popup
    r.ui.input.popup.set(InputPopupPanel::QuickSettings);
    r.sync_popup_viewport();
    r.assert_in_viewport("input-quick-playbook");
    r.assert_in_viewport("input-quick-open-settings");
    r.capture("review_popup_quick_settings_light");

    // 5. Playbook & CheatSheet popups
    r.ui.input.popup.set(InputPopupPanel::CheatSheet);
    r.sync_popup_viewport();
    r.capture("review_popup_cheatsheet_light");

    r.ui.input.popup.set(InputPopupPanel::Playbook);
    r.sync_popup_viewport();
    r.capture("review_popup_playbook_light");
    r.click_keyed("playbook-action-stickers-drawer");
    r.apply_edits();
    assert_eq!(r.ui.input.popup.get_untracked(), InputPopupPanel::Stickers);

    // 6. Authoring popups: Stickers, Phrases, Effects
    r.sync_popup_viewport();
    r.capture("review_popup_stickers_light");

    r.ui.chrome.settings.update(|cfg| {
        Arc::make_mut(cfg)
            .assets
            .phrases
            .push(nanatype_settings::QuickPhrase {
                label: "欢迎打招呼".into(),
                markup: "大家好，欢迎来到直播间～".into(),
                send: false,
                hotkey: None,
            });
    });
    r.ui.input.popup.set(InputPopupPanel::Phrases);
    r.sync_popup_viewport();
    r.capture("review_popup_phrases_light");

    r.ui.input.popup.set(InputPopupPanel::Effects);
    r.sync_popup_viewport();
    r.capture("review_popup_effects_light");

    // 7. Newly migrated toolbar floating popups
    for (panel, name) in [
        (
            InputPopupPanel::VoiceOptions,
            "review_popup_voice_options_light",
        ),
        (InputPopupPanel::Color, "review_popup_color_light"),
        (InputPopupPanel::Size, "review_popup_size_light"),
        (InputPopupPanel::Font, "review_popup_font_light"),
        (InputPopupPanel::Align, "review_popup_align_light"),
        (InputPopupPanel::Stroke, "review_popup_stroke_light"),
        (InputPopupPanel::Ruby, "review_popup_ruby_light"),
    ] {
        r.ui.input.popup.set(panel);
        r.sync_popup_viewport();
        r.capture(name);
    }
    r.ui.input.popup.set(InputPopupPanel::None);
    r.resize(440, 520);
    r.ui.input.popup.set(InputPopupPanel::MoreTools);
    r.sync_popup_viewport();
    r.capture("review_popup_more_tools_light");
}

#[test]
fn journey_c_banners_close_dialog_and_tray_hint() {
    let mut r = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        compact_settings(),
        INPUT_SIZE.0 as u32,
        240,
        input::input_window,
    );

    let parsed = nanatype_markup::parse("你好直播间！");
    let mut view = DisplayView::empty(Entrance {
        kind: EntranceKind::None,
        ms: 0,
    });
    view.revision = 1;
    view.empty = false;
    view.continue_indicator = true;
    view.doc = Arc::new(parsed.doc);
    r.ui.display.display.set(Arc::new(view));
    r.ui.status
        .playback
        .set(nanatype_core::PlaybackStatus::Paused);
    r.ui.input.no_output_hint.set(true);
    settle(&mut r.session);
    r.assert_in_viewport("input-no-output-banner");
    r.assert_in_viewport("input-card-add");
    r.capture("review_banners_active_light");

    let mut active_footer_cfg = compact_settings();
    active_footer_cfg.general.input_mode = InputMode::Mirror;
    active_footer_cfg.overlays.display.lock = Lock::Locked;
    let mut active_footer = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        active_footer_cfg,
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move |ui| {
            ui.chat.reply.set(Some(ChatRef::new(
                ChatUser {
                    uid: "u1".into(),
                    name: "阿宅".into(),
                    avatar: None,
                },
                "这句台词也太可爱了吧！",
                SourceKind::Chat,
            )));
            input::input_window(ui)
        },
    );
    active_footer.assert_in_viewport("input-status-unlock");
    active_footer.assert_in_viewport("input-status-mode");
    active_footer.assert_in_viewport("input-character-picker");
    active_footer.assert_in_viewport("input-reply-cancel");
    let cancel_b = active_footer.keyed("input-reply-cancel").bounds;
    let mode_b = active_footer.keyed("input-status-mode").bounds;
    assert!(
        cancel_b.y + cancel_b.height <= mode_b.y + 1.0
            || cancel_b.x + cancel_b.width <= mode_b.x + 1.0,
        "reply cancel button {cancel_b:?} overlapped mode capsule {mode_b:?}"
    );
    active_footer.capture("review_workbench_mirror_locked_reply_light");

    r.ui.display
        .display
        .set(Arc::new(DisplayView::empty(Entrance {
            kind: EntranceKind::None,
            ms: 0,
        })));
    r.ui.input.no_output_hint.set(false);
    r.ui.input.close_prompt_open.set(true);
    r.resize(INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32);
    r.assert_in_viewport("input-close-dialog");
    r.capture("review_close_dialog_light");

    let mut close_dark = ReviewSession::new(
        Locale::ZhCn,
        true,
        1.0,
        compact_settings(),
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move |ui| {
            ui.input.close_prompt_open.set(true);
            input::input_window(ui)
        },
    );
    close_dark.capture("review_close_dialog_dark");

    for (locale, name) in [
        (Locale::ZhCn, "review_tray_hint_zh"),
        (Locale::EnUs, "review_tray_hint_en"),
    ] {
        let mut tray = ReviewSession::new(
            locale,
            false,
            1.0,
            compact_settings(),
            TRAY_HINT_SIZE.0 as u32,
            TRAY_HINT_SIZE.1 as u32,
            ui::tray_hint::tray_hint_window,
        );
        tray.assert_in_viewport("tray-hint-reopen");
        tray.assert_in_viewport("tray-hint-quit");
        tray.capture(name);
    }
}

#[test]
fn journey_d_expanded_qq_chat_and_script_window() {
    // Populated IM live chat inside Input (Dark theme)
    let mut chat_wb = ReviewSession::new(
        Locale::ZhCn,
        true,
        1.0,
        compact_settings(),
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        move |ui| {
            ui.history.rows_raw.set(Arc::new(vec![Arc::new(HistoryRow {
                key: 1,
                item: HistoryItem {
                    source: SourceId::local(),
                    kind: SourceKind::Typewriter,
                    line: Some(nanatype_model::LineId(1)),
                    author: "奈奈".into(),
                    avatar: None,
                    doc: Document::plain("晚上好呀，欢迎来到直播间！"),
                    at: 100,
                    uid: None,
                    reply: None,
                    event: None,
                },
                reveal: None,
            })]));
            input::input_window(ui)
        },
    );
    chat_wb.assert_in_viewport("input-chat");
    chat_wb.assert_in_viewport("input-composer-card");
    chat_wb.assert_in_viewport("input-toolbar");
    chat_wb.assert_in_viewport("input-actions");
    assert!(chat_wb.maybe_keyed("chat-empty-connect").is_none());
    chat_wb.capture("review_workbench_chat_expanded_dark");

    let mut chat_empty_wb = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        compact_settings(),
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    chat_empty_wb.assert_in_viewport("chat-empty-connect");
    chat_empty_wb.capture("review_workbench_chat_empty_light");

    // Standalone Script window: empty centered state + populated outline state
    let mut script_empty = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        compact_settings(),
        SCRIPT_SIZE.0 as u32,
        SCRIPT_SIZE.1 as u32,
        input::script_window,
    );
    let center_b = script_empty.keyed("script-window-empty-center").bounds;
    let import_b = script_empty.keyed("script-window-empty-import").bounds;
    assert!(
        import_b.y > center_b.y + 40.0,
        "empty script state should be vertically centered inside {center_b:?}, button={import_b:?}"
    );
    script_empty.capture("review_script_empty_light");
    script_empty.click_keyed("script-window-empty-import");
    let msgs = script_empty.messages();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::OpenImport { edit: false })))
    );

    let mut s_script = compact_settings();
    s_script.general.script = true;
    let mut script_pop = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        s_script,
        SCRIPT_SIZE.0 as u32,
        SCRIPT_SIZE.1 as u32,
        move |ui| {
            ui.input.script.set(Some(Arc::new(ScriptView {
                title: "直播开场白".into(),
                lines: vec![
                    LineView {
                        text: "欢迎来到今晚的直播！".into(),
                        paragraph: false,
                        state: LineState::Sent,
                    },
                    LineView {
                        text: "今天我们先试玩一下新特效。".into(),
                        paragraph: true,
                        state: LineState::Pending,
                    },
                    LineView {
                        text: "记得点关注和订阅喔～".into(),
                        paragraph: false,
                        state: LineState::Pending,
                    },
                ],
                cursor: 1,
                sent: 1,
                loaded: false,
            })));
            input::script_window(ui)
        },
    );
    script_pop.capture("review_script_populated_light");
    script_pop.click_keyed("input-script-line-2");
    let msgs = script_pop.messages();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::Jump(2))))
    );
}

#[test]
fn journey_e_settings_pages_search_advanced_and_playbook_cross_window() {
    let mut r = ReviewSession::new(
        Locale::ZhCn,
        false,
        1.0,
        compact_settings(),
        960,
        640,
        settings::settings_window,
    );
    r.capture("review_settings_general_light");

    r.click_keyed("settings-search-input");
    r.session.type_text("OBS").unwrap();
    settle(&mut r.session);
    assert!(r.ui.settings_ui.search.get_untracked().contains("OBS"));
    r.assert_in_viewport("settings-search-clear");
    r.assert_in_viewport("settings-search-result-output-obs");
    r.capture("review_settings_search_obs_light");

    r.click_keyed("settings-search-result-obs-link");
    r.apply_edits();
    assert_eq!(
        r.ui.settings_ui.route.get_untracked(),
        SettingsRoute::Stream(StreamTab::Output)
    );
    assert!(r.ui.settings_ui.advanced_open.get_untracked());
    assert!(r.ui.settings_ui.search.get_untracked().is_empty());
    r.assert_in_viewport("settings-advanced-toggle");
    r.capture("review_settings_stream_extend_advanced_light");

    r.click_keyed("settings-advanced-toggle");
    assert!(!r.ui.settings_ui.advanced_open.get_untracked());

    r.click_keyed("settings-nav-playbook");
    assert!(r.ui.input.playbook_open.get_untracked());
    r.capture("review_settings_playbook_light");

    r.click_keyed("playbook-action-stickers-drawer");
    let msgs = r.apply_edits();
    assert_eq!(r.ui.input.popup.get_untracked(), InputPopupPanel::Stickers);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::Show(AppWindow::Input))))
    );
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::Stickers))
    )));

    r.ui.input.popup.set(InputPopupPanel::None);
    r.click_keyed("playbook-action-effects-drawer");
    let msgs = r.apply_edits();
    assert_eq!(r.ui.input.popup.get_untracked(), InputPopupPanel::Effects);
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::Show(AppWindow::Input))))
    );
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::Effects))
    )));

    r.click_keyed("playbook-action-danmaku-window");
    let msgs = r.messages();
    assert!(msgs.iter().any(|m| matches!(m, Msg::Chat(ChatMsg::Show))));

    let mut look_dark = ReviewSession::new(
        Locale::ZhCn,
        true,
        1.0,
        compact_settings(),
        960,
        640,
        move |ui| {
            ui.settings_ui
                .route
                .set(SettingsRoute::LookPlayback(LookPlaybackTab::Components));
            ui.settings_ui.skin_settings.set(true);
            settings::settings_window(ui)
        },
    );
    look_dark.capture("review_settings_look_dark");

    let mut roles_en = ReviewSession::new(
        Locale::EnUs,
        false,
        1.0,
        compact_settings(),
        960,
        640,
        move |ui| {
            ui.settings_ui
                .route
                .set(SettingsRoute::LookPlayback(LookPlaybackTab::Components));
            ui.settings_ui.character_menu.set(true);
            settings::settings_window(ui)
        },
    );
    roles_en.capture("review_settings_roles_en");
}
