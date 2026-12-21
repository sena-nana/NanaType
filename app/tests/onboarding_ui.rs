//! Headless RuntimeAgentSession tests for Wave 2A views:
//! - `ui::input::onboarding` (4-step in-input coach strip, live highlights, real Appearance/Output popups, completion collapse)
//! - `ui::playbook` (overlay_panel and settings_view, all 7 cards and working button dispatches)
//! - `ui::kit::empty_card*` (`empty_card`, `empty_card_with_action` across locales and themes)

mod common;
use common::settle;

use std::sync::Arc;

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{IntoView, Mount, widget};
use nana_ui::runtime::{ScrollAxes, ScrollView, Stack};
use nana_ui_core::LengthSpec;
use nana_ui_devtools::agent::{AccessibilityDumpNode, RuntimeAgentSession};
use nanatype::i18n::Locale;
use nanatype::msg::{ChatMsg, GlobalAction, Msg, ScriptMsg, SettingsMsg, SpeechMsg, WindowMsg};
use nanatype::ui::settings::{LookPlaybackTab, SettingsRoute};
use nanatype::ui::{InputPopupPanel, Ui, input, kit, playbook};
use nanatype::windows::{AppWindow, INPUT_SIZE};
use nanatype_core::Cmd;
use nanatype_settings::{ONBOARDING_STEPS, Settings};

struct Harness {
    ui: Ui,
    session: RuntimeAgentSession,
    registry: nanatype_skin::SkinRegistry,
}

impl Harness {
    fn new<V: Mount>(
        locale: Locale,
        dark: bool,
        onboarding_done: bool,
        width: u32,
        height: u32,
        mount: impl FnOnce(Ui) -> V,
    ) -> Self {
        let registry = common::registry();
        let skin = registry.load(nanatype_skin::DEFAULT_SKIN).unwrap().skin;
        let mut settings = Settings::default();
        settings.general.onboarding_done = onboarding_done;
        let ui = Ui::new(Arc::new(settings), skin, locale);
        ui.chrome.chrome_dark.set(dark);
        ui.media
            .skins
            .set(Arc::new(nanatype::ui::skin_rows(&registry, locale)));
        let mut session =
            common::session()
                .themed(dark)
                .locale(locale)
                .mount(width, height, move || mount(ui));
        common::settle(&mut session);
        Self {
            ui,
            session,
            registry,
        }
    }

    fn maybe_keyed(&self, key: &str) -> Option<AccessibilityDumpNode> {
        common::maybe_keyed(&self.session, key)
    }

    fn keyed(&self, key: &str) -> AccessibilityDumpNode {
        common::keyed(&self.session, key)
    }

    fn find_by_label(&self, label: &str) -> AccessibilityDumpNode {
        let dump = self.session.accessibility_dump();
        dump.iter()
            .find(|n| n.label.as_deref() == Some(label))
            .cloned()
            .unwrap_or_else(|| {
                let labels: Vec<_> = dump
                    .iter()
                    .filter_map(|n| n.label.as_deref().map(|l| format!("{}:{}", n.role, l)))
                    .collect();
                panic!("missing node with label: {label}; dump={labels:?}")
            })
    }

    fn click_node(&mut self, node: &AccessibilityDumpNode) {
        common::click_node(&mut self.session, node);
    }

    fn click_keyed(&mut self, key: &str) {
        let node = self.keyed(key);
        self.click_node(&node);
    }

    fn apply_edits(&mut self) -> Vec<Msg> {
        common::apply_edits_and_sync(self.ui, &self.registry, &mut self.session)
    }
}

#[test]
fn onboarding_coach_strip_collapses_when_done() {
    let mut h = Harness::new(
        Locale::ZhCn,
        false,
        false,
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    let strip = h.keyed("input-onboarding").bounds;
    let composer = h.keyed("input-composer-card").bounds;
    assert!(strip.height > 0.0 && strip.y + strip.height <= composer.y + 0.5);

    h.click_keyed("onboard-skip-button");
    h.apply_edits();

    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.onboarding_done)
    );
    assert_eq!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.onboarding_step),
        0
    );
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::None
    );
    assert!(h.maybe_keyed("input-onboarding").is_none());
}

#[test]
fn onboarding_four_steps_guide_real_input_controls_and_popups() {
    let (w, h_px) = (INPUT_SIZE.0 as u32, INPUT_SIZE.1 as u32);
    let mut h = Harness::new(Locale::ZhCn, false, false, w, h_px, input::input_window);

    // Coach strip & workbench fit cleanly inside the IM window without clipping.
    let strip = h.keyed("input-onboarding");
    assert!(strip.bounds.width > 200.0 && strip.bounds.height > 0.0);
    assert!(strip.bounds.x + strip.bounds.width <= w as f32 + 0.5);

    // Language switcher inside the coach strip updates s.general.locale.
    h.click_keyed("onboard-language-select");
    let en_option = h.find_by_label(Locale::EnUs.native_name());
    h.click_node(&en_option);
    h.apply_edits();
    assert_eq!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.locale.clone()),
        Some("en-US".to_owned())
    );
    assert_eq!(h.ui.chrome.locale.get_untracked(), Locale::EnUs);

    // The guide explains the composer and leaves interaction to the real editor controls.
    assert!(h.maybe_keyed("onboard-step-0").is_some());
    assert!(h.maybe_keyed("onboard-step-cue").is_some());
    assert!(h.maybe_keyed("onboard-fill-sample-btn").is_none());

    // Step 1 (Appearance): clicking real bottom `外观` capsule opens Appearance popup WITHOUT dismissing coach strip.
    h.click_keyed("onboard-next-button");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), 1);
    assert_eq!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.onboarding_step),
        1
    );
    assert!(h.maybe_keyed("onboard-step-1").is_some());

    h.click_keyed("input-status-appearance");
    h.apply_edits();
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::Appearance
    );
    assert!(h.maybe_keyed("input-onboarding-hidden").is_some());

    // Appearance popover picks skin directly; Character popover edits speaker name directly.
    let app_box = h.keyed("input-overlay-appearance").bounds;
    for _ in 0..8 {
        // The skin grid is virtual: off-screen rows are not built yet.
        let node = h.maybe_keyed("input-skin-choice-nanatype.forest");
        if let Some(node) = node.filter(|n| {
            n.bounds.y >= app_box.y + 4.0
                && n.bounds.y + n.bounds.height <= app_box.y + app_box.height - 4.0
        }) {
            h.click_node(&node);
            break;
        }
        h.session
            .scroll_by(
                app_box.x + app_box.width / 2.0,
                app_box.y + app_box.height / 2.0,
                0.0,
                -180.0,
            )
            .unwrap();
        settle(&mut h.session);
    }
    h.apply_edits();
    assert_eq!(
        h.ui.chrome.settings.with_untracked(|s| s.skin.id.clone()),
        "nanatype.forest"
    );

    h.ui.input.popup.set(InputPopupPanel::Character);
    settle(&mut h.session);
    h.click_keyed("input-character-rename");
    settle(&mut h.session);
    let speaker = h.keyed("input-character-speaker");
    assert!(h.session.click_node(speaker.id).unwrap());
    h.session.type_text("Miku").unwrap();
    h.apply_edits();
    assert_eq!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.active_character().name),
        "Miku"
    );

    // Step 2 (Output): clicking real top `直播` capsule opens Output popover while keeping coach strip state.
    h.ui.input.popup.set(InputPopupPanel::None);
    settle(&mut h.session);
    assert!(h.maybe_keyed("input-onboarding").is_some());
    h.click_keyed("onboard-next-button");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), 2);
    assert_eq!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.onboarding_step),
        2
    );
    assert!(h.maybe_keyed("onboard-step-2").is_some());

    h.click_keyed("input-status-output");
    h.apply_edits();
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::Output
    );
    assert!(h.maybe_keyed("input-onboarding-hidden").is_some());

    // Output popover toggles real Spout output and Desktop Display overlay.
    h.click_keyed("input-output-spout-toggle");
    h.apply_edits();
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.output.display.enabled)
    );
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.overlays.display.visible)
    );
    h.click_keyed("input-output-display-toggle");
    h.apply_edits();
    assert!(
        !h.ui
            .chrome
            .settings
            .with_untracked(|s| s.overlays.display.visible)
    );
    h.click_keyed("input-output-display-toggle");
    h.apply_edits();
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.overlays.display.visible)
    );

    // Step 3 (Cards): the "+" atop the card stack is there to point at.
    h.ui.input.popup.set(InputPopupPanel::None);
    settle(&mut h.session);
    assert!(h.maybe_keyed("input-onboarding").is_some());
    h.click_keyed("onboard-next-button");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), 3);
    assert!(h.maybe_keyed("onboard-step-3").is_some());
    assert!(h.maybe_keyed("input-card-add").is_some());

    // Step 4 (Tools & More): the real toolbar Stickers button opens its popup.
    h.click_keyed("onboard-next-button");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), 4);
    assert!(h.maybe_keyed("onboard-step-4").is_some());

    h.click_keyed("input-tb-stickers");
    h.apply_edits();
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::Stickers
    );
    assert!(h.maybe_keyed("input-onboarding-hidden").is_some());

    // Back & Next & Complete.
    h.ui.input.popup.set(InputPopupPanel::None);
    settle(&mut h.session);
    h.click_keyed("onboard-back-button");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), 3);
    h.click_keyed("onboard-next-button");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), ONBOARDING_STEPS - 1);

    h.click_keyed("onboard-next-button");
    h.apply_edits();
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.onboarding_done)
    );
    assert_eq!(
        h.ui.chrome
            .settings
            .with_untracked(|s| s.general.onboarding_step),
        0
    );
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::None
    );
    assert!(h.maybe_keyed("input-onboarding").is_none());
}

#[test]
fn playbook_overlay_and_settings_render_all_seven_cards_and_dispatch_actions() {
    let mut h = Harness::new(Locale::ZhCn, false, true, 640, 560, |ui| {
        ui.input.popup.set(InputPopupPanel::Playbook);
        playbook::overlay_panel(ui)
    });

    for key in [
        "playbook-card-stickers",
        "playbook-card-effects",
        "playbook-card-danmaku",
        "playbook-card-voice",
        "playbook-card-script",
        "playbook-card-avatar",
        "playbook-card-profiles",
    ] {
        let node = h.keyed(key);
        assert!(node.bounds.width > 0.0 && node.bounds.height > 0.0);
        assert!(node.bounds.x + node.bounds.width <= 640.5, "{key} clipped");

        // The actions sit in the card's top-right corner, above the steps.
        let actions = h.keyed(&format!("{key}-actions")).bounds;
        let card_right = node.bounds.x + node.bounds.width;
        let first_step = h.keyed(&format!("{key}-step-1")).bounds;
        assert!(
            actions.x + actions.width <= card_right + 0.5
                && actions.x + actions.width >= card_right - 32.0,
            "{key} actions not right-aligned: {actions:?} in {:?}",
            node.bounds
        );
        assert!(
            actions.y + actions.height <= first_step.y + 0.5,
            "{key} actions not above the steps"
        );

        // Three illustrated steps side by side, each inside its card.
        let mut prev_right = node.bounds.x;
        for step in 1..=3 {
            let tile = h.keyed(&format!("{key}-step-{step}"));
            let art = h.keyed(&format!("{key}-step-{step}-art"));
            assert!(
                tile.bounds.x >= prev_right - 0.5,
                "{key} step {step} overlaps the one before it"
            );
            assert!(
                tile.bounds.x + tile.bounds.width <= node.bounds.x + node.bounds.width + 0.5,
                "{key} step {step} spills out of its card"
            );
            assert!(
                art.bounds.width > 60.0 && art.bounds.height > 40.0,
                "{key} step {step} illustration too small: {:?}",
                art.bounds
            );
            prev_right = tile.bounds.x + tile.bounds.width;
        }
    }

    // Helper to scroll an action button into view in the overlay scrollview before clicking.
    let scroll_and_click = |h: &mut Harness, btn_key: &str| {
        for _ in 0..8 {
            let b = h.keyed(btn_key).bounds;
            if b.y >= 56.0 && b.y + b.height <= 540.0 {
                h.click_node(&h.keyed(btn_key));
                return;
            }
            let dy = if b.y < 56.0 { 220.0 } else { -220.0 };
            h.session.scroll_by(320.0, 300.0, 0.0, dy).unwrap();
            settle(&mut h.session);
        }
        panic!("could not scroll {btn_key} into view");
    };

    // Card 1: Stickers popup + Assets settings
    scroll_and_click(&mut h, "playbook-action-stickers-drawer");
    let msgs = h.apply_edits();
    assert_eq!(h.ui.input.popup.get_untracked(), InputPopupPanel::Stickers);
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::Stickers))
    )));

    h.ui.input.popup.set(InputPopupPanel::Playbook);
    settle(&mut h.session);
    scroll_and_click(&mut h, "playbook-action-stickers-settings");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::SettingsTarget { .. })))
    );

    // Card 2: Play sample markup + Effects popup
    scroll_and_click(&mut h, "playbook-action-effects-sample");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter().any(|m| match m {
            Msg::Core(Cmd::SendMarkup(s)) => s.contains("[wave]") && s.contains("[shake]"),
            _ => false,
        }),
        "expected expressive sample SendMarkup"
    );

    scroll_and_click(&mut h, "playbook-action-effects-drawer");
    let msgs = h.apply_edits();
    assert_eq!(h.ui.input.popup.get_untracked(), InputPopupPanel::Effects);
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::Effects))
    )));

    // Card 3: Danmaku Chat pane + Platforms settings
    h.ui.input.popup.set(InputPopupPanel::Playbook);
    settle(&mut h.session);
    scroll_and_click(&mut h, "playbook-action-danmaku-window");
    let msgs = h.apply_edits();
    assert!(msgs.iter().any(|m| matches!(m, Msg::Chat(ChatMsg::Show))));

    scroll_and_click(&mut h, "playbook-action-danmaku-settings");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::SettingsTarget { .. })))
    );

    // Card 4: Speech toggle + Voice settings
    scroll_and_click(&mut h, "playbook-action-voice-toggle");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Speech(SpeechMsg::Toggle)))
    );

    scroll_and_click(&mut h, "playbook-action-voice-settings");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::SettingsTarget { .. })))
    );

    // Card 5: Script window + Script import
    scroll_and_click(&mut h, "playbook-action-script-window");
    let msgs = h.apply_edits();
    assert!(h.ui.chrome.settings.with_untracked(|s| s.general.script));
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::Show(AppWindow::Script))))
    );

    scroll_and_click(&mut h, "playbook-action-script-import");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Script(ScriptMsg::OpenImport { edit: false })))
    );

    // Card 6: Avatar integrations settings
    scroll_and_click(&mut h, "playbook-action-avatar-settings");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::SettingsTarget { .. })))
    );

    // Card 7: Quick summon + Profiles settings
    scroll_and_click(&mut h, "playbook-action-quick-summon");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Hotkey(GlobalAction::QuickInput)))
    );

    scroll_and_click(&mut h, "playbook-action-profiles-settings");
    let msgs = h.apply_edits();
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Msg::Window(WindowMsg::SettingsTarget { .. })))
    );

    // Close button clears input_popup
    h.ui.input.popup.set(InputPopupPanel::Playbook);
    settle(&mut h.session);
    h.click_keyed("playbook-close");
    h.apply_edits();
    assert_eq!(h.ui.input.popup.get_untracked(), InputPopupPanel::None);

    // Settings view card grid across themes/locales
    for (locale, dark) in [
        (Locale::ZhCn, false),
        (Locale::EnUs, true),
        (Locale::JaJp, false),
    ] {
        let s = Harness::new(locale, dark, true, 720, 640, playbook::settings_view);
        let root = s.keyed("playbook-settings-view");
        assert!(root.bounds.width <= 720.5);
        assert!(s.keyed("playbook-card-stickers").bounds.width >= 320.0);
        assert!(s.keyed("playbook-card-profiles").bounds.height > 0.0);
        let art = s.keyed("playbook-card-profiles-step-3-art").bounds;
        assert!(art.width > 60.0 && art.height > 40.0, "{locale:?}: {art:?}");
    }
}

#[test]
fn empty_state_cards_render_without_clipping_across_locales_and_themes() {
    for locale in Locale::ALL {
        for dark in [false, true] {
            let mut h = Harness::new(locale, dark, true, 360, 720, |ui| {
                widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
                    l.width = Some(LengthSpec::Fill);
                    l.height = Some(LengthSpec::Fill);
                }))
                .children(
                    widget(Stack::column(0.0).width(LengthSpec::Fill)).children((
                        kit::empty_card(
                            ui,
                            ti::INFO_CIRCLE,
                            "empty-stickers-title",
                            "empty-stickers-body",
                        ),
                        kit::empty_card_with_action(
                            ui,
                            ti::SPARKLES,
                            "empty-effects-title",
                            "empty-effects-body",
                            "empty-effects-action",
                            || Msg::PlaySample,
                        ),
                        kit::empty_card_with_action(
                            ui,
                            ti::STICKER,
                            "empty-stickers-title",
                            "empty-stickers-body",
                            "empty-stickers-action",
                            || Msg::PlaySample,
                        ),
                        kit::empty_card_with_action(
                            ui,
                            ti::QUOTE,
                            "empty-phrases-title",
                            "empty-phrases-body",
                            "empty-phrases-action",
                            || Msg::PlaySample,
                        ),
                        kit::empty_card_with_action(
                            ui,
                            ti::MESSAGES,
                            "empty-chat-title",
                            "empty-chat-body",
                            "empty-chat-action",
                            || Msg::PlaySample,
                        ),
                        kit::empty_card_with_action(
                            ui,
                            ti::FILE_TEXT,
                            "empty-script-title",
                            "empty-script-body",
                            "empty-script-action",
                            || Msg::PlaySample,
                        ),
                        kit::empty_card_with_action(
                            ui,
                            ti::MICROPHONE,
                            "empty-voice-title",
                            "empty-voice-body",
                            "empty-voice-action",
                            || Msg::PlaySample,
                        ),
                    )),
                )
                .into_any()
            });

            let dump = h.session.accessibility_dump();
            for node in &dump {
                assert!(
                    node.bounds.x >= -0.5 && node.bounds.x + node.bounds.width <= 360.5,
                    "node clipped horizontally in {locale:?} dark={dark}: {node:?}"
                );
            }

            let action_btn = h.find_by_label(&h.ui.now_t("empty-effects-action"));
            assert!(action_btn.bounds.height > 0.0);
            h.click_node(&action_btn);
            let msgs = h.apply_edits();
            assert!(msgs.iter().any(|m| matches!(m, Msg::PlaySample)));
        }
    }
}

#[test]
fn onboarding_explains_controls_without_completion_badges() {
    let mut h = Harness::new(
        Locale::ZhCn,
        false,
        false,
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    h.ui.onboarding.step.set(3);
    settle(&mut h.session);
    assert!(h.maybe_keyed("onboard-step-3").is_some());
    assert!(h.maybe_keyed("onboard-step-cue").is_some());
    assert!(h.maybe_keyed("onboard-step-done-badge").is_none());
}

#[test]
fn restarting_onboarding_in_progress_resets_step() {
    let mut h = Harness::new(
        Locale::ZhCn,
        false,
        false,
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    for _ in 0..3 {
        h.click_keyed("onboard-next-button");
        h.apply_edits();
    }
    h.click_keyed("input-tb-stickers");
    h.apply_edits();
    assert_eq!(h.ui.onboarding.step.get_untracked(), 3);

    common::apply_ui_msgs(h.ui, vec![InputPopupPanel::None.show_msg()]);
    settle(&mut h.session);
    h.click_keyed("input-status-settings");
    h.apply_edits();
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::QuickSettings
    );

    h.click_keyed("input-quick-reopen-onboarding");
    h.apply_edits();

    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::None
    );
    assert_eq!(h.ui.onboarding.step.get_untracked(), 0);
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| !s.general.onboarding_done
                && s.general.onboarding_step == 0
                && s.overlays.display.visible)
    );
    assert!(h.maybe_keyed("input-onboarding").is_some());
}

#[test]
fn onboarding_cards_step_adds_custom_scene_cards() {
    let mut h = Harness::new(
        Locale::ZhCn,
        false,
        false,
        INPUT_SIZE.0 as u32,
        INPUT_SIZE.1 as u32,
        input::input_window,
    );
    h.ui.onboarding.step.set(3);
    settle(&mut h.session);
    assert!(h.maybe_keyed("onboard-step-3").is_some());

    // The "+" the step points at leads to Settings › Components, where a
    // scene is added; a scene added there gets its card.
    h.click_keyed("input-card-add");
    h.apply_edits();
    assert!(
        h.maybe_keyed("input-card-add-scene-nanatype.clock")
            .is_none()
    );
    h.click_keyed("input-card-manage-components");
    let rest = h.apply_edits();
    assert!(rest.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
            ..
        })
    )));
    common::apply_ui_msgs(
        h.ui,
        vec![Msg::Settings(SettingsMsg::AddCustomOverlay {
            template: nanatype_template::TEMPLATE_NOW_PLAYING.into(),
        })],
    );
    settle(&mut h.session);
    assert!(h.ui.chrome.settings.with_untracked(|s| {
        s.overlays.custom.len() == 1
            && s.overlays.custom[0].id == "scene-1"
            && s.overlays.custom[0].template.as_deref()
                == Some(nanatype_template::TEMPLATE_NOW_PLAYING)
            && s.overlays.custom[0].overlay.visible
    }));
    assert!(h.maybe_keyed("input-card-scene-scene-1").is_some());

    // Its card opens on that scene and hides its window.
    h.click_keyed("input-card-scene-scene-1");
    h.apply_edits();
    assert_eq!(
        nanatype::ui::effective_input_popup(h.ui),
        InputPopupPanel::Scene
    );
    assert_eq!(
        h.ui.input.scene_card.get_untracked().as_deref(),
        Some("scene-1")
    );
    // Its params are on its page; the card keeps its quick switches.
    assert!(h.maybe_keyed("overlay-params-custom.scene-1").is_none());
    h.click_keyed("input-scene-card-window");
    h.apply_edits();
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| !s.overlays.custom[0].overlay.visible)
    );
    h.ui.input.popup.set(InputPopupPanel::None);
    settle(&mut h.session);

    // "Lock all" in the Output popover locks and unlocks custom overlays too.
    h.click_keyed("input-status-output");
    h.apply_edits();
    h.click_keyed("input-win-lock-toggle");
    h.apply_edits();
    assert!(h.ui.chrome.settings.with_untracked(|s| {
        s.overlays.custom[0].overlay.lock == nanatype_settings::Lock::Locked
    }));
    h.click_keyed("input-win-lock-toggle");
    h.apply_edits();
    assert!(
        h.ui.chrome
            .settings
            .with_untracked(|s| !s.overlays.any_locked())
    );
    h.ui.input.popup.set(InputPopupPanel::None);
    settle(&mut h.session);
}
