//! User-flow regressions against the production settings view and pointer router.

mod common;

use std::sync::Arc;

use nana_ui::runtime::{StableNodeId, TextInputGeometry};
use nana_ui_devtools::agent::{
    A11yFilter, AccessibilityDumpNode, AgentSession, RuntimeAgentSession,
};
use nana_ui_platform::InputModifiers;
use nanatype::i18n::Locale;
use nanatype::{
    msg::{Msg, SkinMsg, WindowMsg},
    ui::{
        Ui,
        settings::{
            self, AssetsVoiceTab, DanmakuHistoryTab, LookPlaybackTab, Page, SettingsRoute,
            StreamTab,
        },
    },
};
use nanatype_settings::{CloseAction, Settings};

struct Fixture {
    ui: Ui,
    session: RuntimeAgentSession,
    registry: nanatype_skin::SkinRegistry,
}

impl Fixture {
    fn new(locale: Locale, onboarding: bool, route: SettingsRoute) -> Self {
        let registry = common::registry();
        let skin = registry.load(nanatype_skin::DEFAULT_SKIN).unwrap().skin;
        let mut settings = Settings::default();
        settings.general.onboarding_done = !onboarding;
        let ui = Ui::new(Arc::new(settings), skin, locale);
        ui.media
            .skins
            .set(Arc::new(nanatype::ui::skin_rows(&registry, locale)));
        ui.settings_ui.route.set(route);
        let session = common::session()
            .themed(false)
            .mount(720, 480, move || settings::settings_window(ui));
        let mut f = Self {
            ui,
            session,
            registry,
        };
        let active = f.ui.chrome.settings.get_untracked().skin.id.clone();
        f.prepare(&active);
        f
    }

    /// What the program does when the preview asks for skin `id`'s stage.
    fn prepare(&mut self, id: &str) {
        nanatype::ui::prepare_skin_preview(self.ui, &self.registry, id, false).unwrap();
        self.session.flush().unwrap();
    }

    fn find(&self, role: &str, key: &str) -> AccessibilityDumpNode {
        let label = self.ui.now_t(key);
        self.session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.role == role && n.label.as_deref() == Some(&label))
            .unwrap_or_else(|| panic!("missing {role}: {key}"))
    }

    fn keyed(&self, key: &str) -> AccessibilityDumpNode {
        common::keyed(&self.session, key)
    }

    fn scroll(&mut self, x: f32, dy: f32) {
        self.session.scroll_by(x, 300.0, 0.0, dy).unwrap();
    }

    fn reach(
        &mut self,
        x: f32,
        bottom: f32,
        find: impl Fn(&Self) -> AccessibilityDumpNode,
    ) -> AccessibilityDumpNode {
        for _ in 0..4 {
            let node = find(self);
            if node.bounds.y >= 56.0 && node.bounds.y + node.bounds.height <= bottom {
                return node;
            }
            self.scroll(x, 200.0 - node.bounds.y);
        }
        panic!("unreachable control: {:?}", find(self));
    }

    fn click(&mut self, node: &AccessibilityDumpNode) {
        let b = &node.bounds;
        self.session
            .click_xy(b.x + b.width / 2.0, b.y + b.height / 2.0)
            .unwrap();
    }

    fn messages(&mut self) -> Vec<Msg> {
        common::take_msgs(&mut self.session)
    }

    fn apply_edits(&mut self) {
        let mut settings = (*self.ui.chrome.settings.get_untracked()).clone();
        for message in self.messages() {
            match message {
                Msg::Settings(smsg) => {
                    let _ = common::apply_test_settings_msg(&mut settings, smsg);
                }
                Msg::Skin(SkinMsg::ApplyLook(pending)) => {
                    common::apply_look(&mut settings, &pending);
                    nanatype::ui::preview::discard(*self.ui);
                }
                _ => {}
            }
        }
        self.ui.chrome.settings.set(Arc::new(settings));
        self.session.flush().unwrap();
    }

    fn preview(&self, width: u32, skin: &nanatype_skin::PreparedSkin) -> f32 {
        let container = self.keyed("skin-preview").bounds;
        let column = self.keyed("skin-preview-stage-column").bounds;
        let display = self.keyed("skin-preview-display-box").bounds;
        let history = self.keyed("skin-preview-history-box").bounds;
        assert!(container.x >= 196.0 && container.x + container.width <= width as f32 + 0.5);
        assert!(display.x > container.x && history.x > container.x);
        assert!(
            history.x + history.width <= column.x + column.width + 0.5,
            "clipped preview"
        );
        // The now-playing card is under the dialogue, in skins that draw it.
        if let Some(song) = common::maybe_keyed(&self.session, "skin-preview-song-box") {
            let song = song.bounds;
            assert!(song.y >= display.y + display.height, "samples overlap");
            assert!(song.x + song.width <= history.x, "samples overlap");
        }
        // Side by side, neither over the other, in every width.
        assert!(display.x + display.width <= history.x, "samples overlap");
        for (sample, history) in [(&display, false), (&history, true)] {
            let logical = nanatype::ui::settings::preview::default_size(skin, history);
            assert!(sample.width <= logical[0] + 0.5, "upscaled sample");
            assert!(sample.height <= 240.5, "sample too tall: {sample:?}");
        }
        history.width
    }
}

/// Appearance & Playback with the character menu open.
fn character_menu(locale: Locale) -> Fixture {
    let mut f = Fixture::new(
        locale,
        false,
        SettingsRoute::LookPlayback(LookPlaybackTab::Components),
    );
    f.ui.settings_ui.character_menu.set(true);
    f.session.flush().unwrap();
    f
}

/// The character menu keeps the name field usable and its tools inside the
/// window, in every locale and at the smallest window size.
#[test]
fn the_character_menu_fits_in_all_locales_and_window_sizes() {
    for locale in Locale::ALL {
        let mut f = character_menu(locale);
        for (w, h) in [(720, 480), (920, 660)] {
            f.session.set_viewport(w, h, 1.0).unwrap();
            f.session.flush().unwrap();
            let name = f.find("text-input", "general-speaker");
            assert!(name.bounds.width >= 96.0, "{locale:?} {w}x{h}: {name:?}");
            for key in ["look-character-new", "look-character-0"] {
                let b = f.keyed(key).bounds;
                assert!(
                    b.width > 0.0 && b.x + b.width <= w as f32 && b.y + b.height <= h as f32,
                    "{locale:?} {w}x{h}: {key} {b:?}"
                );
            }
        }
    }
}

/// Typing a name in the menu keeps it open and the field focused, and the
/// trigger follows the new name.
#[test]
fn typing_a_name_in_the_character_menu_keeps_it_open() {
    let mut f = character_menu(Locale::ZhCn);
    let field = f.find("text-input", "general-speaker");
    f.click(&field);
    f.session.type_text("七").unwrap();
    f.apply_edits();
    f.session.flush().unwrap();
    let id = StableNodeId::new(field.id).unwrap();
    let world = f.session.document().context().world();
    assert_eq!(world.focused(f.session.document().document()), Some(id));
    assert!(f.ui.settings_ui.character_menu.get_untracked());
    let name =
        f.ui.chrome
            .settings
            .get_untracked()
            .general
            .active_character()
            .name
            .clone();
    assert!(name.ends_with('七'), "{name}");
}

/// The name colour's picker opens over the menu, and pressing inside the
/// picker leaves the menu open.
#[test]
fn the_name_colour_picker_opens_inside_the_character_menu() {
    let mut f = character_menu(Locale::ZhCn);
    let before = f.session.accessibility_dump().len();
    let well = f.keyed("look-character-color");
    // The swatch at the field's start opens the picker (the hex text does not).
    let b = well.bounds.clone();
    f.session
        .click_xy(b.x + b.height / 2.0, b.y + b.height / 2.0)
        .unwrap();
    f.session.flush().unwrap();
    assert!(
        f.ui.settings_ui.character_menu.get_untracked(),
        "menu closed"
    );
    let dump = f.session.accessibility_dump();
    assert!(dump.len() > before, "the picker did not open");
    // Press the picker's newest part, below the well.
    let inner = dump
        .iter()
        .filter(|n| n.bounds.width > 0.0 && n.bounds.y > well.bounds.y + well.bounds.height)
        .max_by(|a, b| a.id.cmp(&b.id))
        .cloned()
        .expect("picker content");
    f.click(&inner);
    f.session.flush().unwrap();
    assert!(
        f.ui.settings_ui.character_menu.get_untracked(),
        "pressing in the picker closed the menu"
    );
}

/// Other places that edit characters open Appearance & Playback with the
/// menu open; there is no Characters page.
#[test]
fn editing_characters_elsewhere_opens_the_menu() {
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    let msg = nanatype::ui::settings::open_characters(f.ui);
    assert!(f.ui.settings_ui.character_menu.get_untracked());
    assert!(matches!(
        msg,
        Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::LookPlayback(LookPlaybackTab::Components),
            advanced: false,
        })
    ));
    f.ui.settings_ui
        .route
        .set(SettingsRoute::LookPlayback(LookPlaybackTab::Sound));
    assert!(matches!(
        nanatype::ui::settings::open_characters(f.ui),
        Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::LookPlayback(LookPlaybackTab::Sound),
            ..
        })
    ));
    f.session.flush().unwrap();
    let _ = f.keyed("look-character-new");
}

/// The empty speaker field: a click focuses it with a caret, the focus fill
/// and a firmer neutral border (never the accent edge); typing and Backspace
/// edit the setting.
#[test]
fn the_empty_speaker_field_takes_a_click_typing_and_backspace() {
    let palette = nanatype::ui::kit::theme::palette(false);
    let mut f = character_menu(Locale::ZhCn);
    let field = f.find("text-input", "general-speaker");
    f.click(&field);
    let id = StableNodeId::new(field.id).unwrap();
    let world = f.session.document().context().world();
    assert_eq!(world.focused(f.session.document().document()), Some(id));
    let Some(TextInputGeometry {
        caret,
        background,
        border,
        ..
    }) = world.text_input_geometry(id)
    else {
        panic!("general-speaker: the focused field has no geometry");
    };
    assert!(
        caret.is_some_and(|c| c.height > 0.0),
        "general-speaker: no caret"
    );
    let paint = |c: [f32; 4]| nana_ui_core::PaintColor::from(c);
    assert_eq!(border, Some(paint(palette.border_strong.as_rgba_array())));
    assert_ne!(border, Some(paint(palette.focus_border.as_rgba_array())));
    assert!(background.is_some_and(|b| b != paint(palette.background.as_rgba_array())));
    f.session.type_text("ab").unwrap();
    f.session
        .key_press("Backspace", "Backspace", InputModifiers::default())
        .unwrap();
    f.apply_edits();
    assert_eq!(
        f.ui.chrome
            .settings
            .get_untracked()
            .general
            .active_character()
            .name,
        "a"
    );
}

#[test]
fn subtabs_switch_within_merged_pages() {
    for (page, expected_tabs) in [
        (Page::TypingHotkeys, 3),
        (Page::LookPlayback, 3),
        (Page::AssetsVoice, 3),
        (Page::DanmakuHistory, 4),
        (Page::Stream, 3),
    ] {
        assert_eq!(page.subtab_routes().len(), expected_tabs);
        let mut f = Fixture::new(Locale::ZhCn, false, page.default_route());
        for &route in page.subtab_routes() {
            let key = route.subtab_key().unwrap();
            let tab = f.find("radio", key);
            f.click(&tab);
            let msgs = common::apply_ui_msgs(f.ui, f.messages());
            f.session.flush().unwrap();
            assert_eq!(f.ui.settings_ui.route.get_untracked(), route);
            assert!(msgs.iter().any(|m| matches!(
                m,
                Msg::Window(WindowMsg::SettingsTarget { route: r, advanced: false })
                if *r == route
            )));
        }
    }
}

#[test]
fn collapsible_advanced_expands_and_collapses_on_click() {
    let mut f = Fixture::new(Locale::EnUs, false, SettingsRoute::General);
    assert!(!f.ui.settings_ui.advanced_open.get_untracked());
    let has_proxy = |f: &Fixture| {
        let label = f.ui.now_t("general-proxy");
        f.session
            .accessibility_dump()
            .iter()
            .any(|n| n.label.as_deref() == Some(label.as_str()))
    };
    assert!(!has_proxy(&f), "Advanced starts collapsed");
    let toggle = f.reach(650.0, 480.0, |f| f.keyed("settings-advanced-toggle"));
    f.click(&toggle);
    f.session.flush().unwrap();
    assert!(f.ui.settings_ui.advanced_open.get_untracked());
    assert!(has_proxy(&f), "clicking toggle reveals Advanced settings");
    let toggle = f.reach(650.0, 480.0, |f| f.keyed("settings-advanced-toggle"));
    f.click(&toggle);
    // Collapsing animates out: let the exit finish before the rows go.
    common::settle(&mut f.session);
    assert!(!f.ui.settings_ui.advanced_open.get_untracked());
    assert!(!has_proxy(&f), "clicking toggle again collapses Advanced");
}

#[test]
fn settings_search_matches_aliases_and_jumps_to_advanced_target() {
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.session.type_text("OBS").unwrap();
    f.session.flush().unwrap();
    assert!(f.ui.settings_ui.search.get_untracked().contains("OBS"));
    let _ = f.keyed("settings-search-results");
    let obs_hit = f.reach(650.0, 480.0, |f| f.keyed("settings-search-result-obs-link"));
    f.click(&obs_hit);
    let msgs = common::apply_ui_msgs(f.ui, f.messages());
    f.session.flush().unwrap();
    assert_eq!(
        f.ui.settings_ui.route.get_untracked(),
        SettingsRoute::Stream(StreamTab::Output)
    );
    assert!(f.ui.settings_ui.advanced_open.get_untracked());
    assert!(f.ui.settings_ui.search.get_untracked().is_empty());
    let _ = f.find("switch", "obs-link");
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::Stream(StreamTab::Output),
            advanced: true
        })
    )));
}

#[test]
fn settings_search_finds_typing_sound_and_opens_sound_subtab() {
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.session.type_text("打字音").unwrap();
    f.session.flush().unwrap();
    assert!(f.ui.settings_ui.search.get_untracked().contains("打字音"));
    let _ = f.keyed("settings-search-results");
    let sound_hit = f.reach(650.0, 480.0, |f| f.keyed("settings-search-result-sound"));
    f.click(&sound_hit);
    let msgs = common::apply_ui_msgs(f.ui, f.messages());
    f.session.flush().unwrap();
    assert_eq!(
        f.ui.settings_ui.route.get_untracked(),
        SettingsRoute::LookPlayback(LookPlaybackTab::Sound)
    );
    assert!(f.ui.settings_ui.search.get_untracked().is_empty());
    let _ = f.find("switch", "playback-keystroke");
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::SettingsTarget {
            route: SettingsRoute::LookPlayback(LookPlaybackTab::Sound),
            advanced: false
        })
    )));
}

#[test]
fn playbook_nav_opens_guide_in_settings_and_clears_on_page_click() {
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    let nav_playbook = f.keyed("settings-nav-playbook");
    f.click(&nav_playbook);
    f.session.flush().unwrap();
    assert!(f.ui.input.playbook_open.get_untracked());
    let _ = f.keyed("playbook-settings-view");

    let roles = f.find("list-item", Page::LookPlayback.label_key());
    f.click(&roles);
    common::apply_ui_msgs(f.ui, f.messages());
    f.session.flush().unwrap();
    assert!(!f.ui.input.playbook_open.get_untracked());
}

#[test]
fn close_action_selector_updates_general_setting() {
    for locale in Locale::ALL {
        let mut f = Fixture::new(locale, false, SettingsRoute::General);
        let row = f.reach(650.0, 480.0, |f| f.find("generic", "wb-close-action"));
        let filter = A11yFilter {
            root: Some(row.id),
            ..A11yFilter::default()
        };
        let combo = f
            .session
            .filtered_accessibility(&filter)
            .0
            .into_iter()
            .find(|n| matches!(n.role.as_str(), "combo-box" | "combobox" | "button"))
            .unwrap_or_else(|| {
                let all: Vec<_> = f
                    .session
                    .filtered_accessibility(&filter)
                    .0
                    .into_iter()
                    .map(|n| (n.role, n.label))
                    .collect();
                panic!("wb-close-action select not found inside row; children={all:?}")
            });
        f.click(&combo);
        f.session.flush().unwrap();
        let tray_label = f.ui.now_t(nanatype::ui::close_action_label_key(
            CloseAction::MinimizeToTray,
        ));
        let option = f
            .session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.role == "option" && n.label.as_deref() == Some(tray_label.as_str()))
            .unwrap_or_else(|| panic!("{locale:?}: missing close action option {tray_label:?}"));
        f.click(&option);
        f.apply_edits();
        assert_eq!(
            f.ui.chrome.settings.get_untracked().general.close_action,
            CloseAction::MinimizeToTray
        );
    }
}

#[test]
fn about_reopen_onboarding_resets_state_and_shows_input_window() {
    let mut f = Fixture::new(Locale::EnUs, false, SettingsRoute::About);
    let mut seeded = (*f.ui.chrome.settings.get_untracked()).clone();
    seeded.general.onboarding_done = true;
    seeded.general.onboarding_step = 2;
    f.ui.chrome.settings.set(Arc::new(seeded));
    f.ui.onboarding.step.set(2);
    f.session.flush().unwrap();

    let row = f.reach(650.0, 480.0, |f| f.find("generic", "about-setup-guide"));
    let filter = A11yFilter {
        root: Some(row.id),
        role: Some("button".into()),
        ..A11yFilter::default()
    };
    let btn = f
        .session
        .filtered_accessibility(&filter)
        .0
        .into_iter()
        .next()
        .expect("about-setup-guide button");
    f.click(&btn);
    let msgs = common::apply_ui_msgs(f.ui, f.messages());
    assert!(msgs.iter().any(|m| matches!(
        m,
        Msg::Window(WindowMsg::Show(nanatype::windows::AppWindow::Input))
    )));
    let updated = f.ui.chrome.settings.get_untracked();
    assert!(!updated.general.onboarding_done);
    assert_eq!(updated.general.onboarding_step, 0);
    assert_eq!(f.ui.onboarding.step.get_untracked(), 0);
}

#[test]
fn sidebar_reaches_every_page_and_new_pages_start_at_the_top() {
    for locale in Locale::ALL {
        let mut f = Fixture::new(locale, false, SettingsRoute::General);
        let draft = Arc::new(nanatype_model::Document::plain("保留草稿"));
        f.ui.editor.draft.set(draft.clone());
        let about_y = f.find("list-item", "settings-about").bounds.y;
        assert!(about_y > 380.0 && about_y < 480.0);
        for page in Page::ALL.into_iter().filter(|page| page.listed()) {
            f.ui.input.playbook_open.set(true);
            f.session.flush().unwrap();
            let bottom = if page == Page::About { 480.0 } else { about_y };
            let nav = f.reach(100.0, bottom, |f| f.find("list-item", page.label_key()));
            f.click(&nav);
            let msgs = common::apply_ui_msgs(f.ui, f.messages());
            f.session.flush().unwrap();
            assert!(!f.ui.input.playbook_open.get_untracked());
            let target = page.default_route();
            assert!(msgs.iter().any(|m| matches!(
                m,
                Msg::Window(WindowMsg::SettingsTarget { route, advanced: false })
                    if *route == target
            )));
            f.ui.settings_ui.route.set(target);
            f.session.flush().unwrap();
            let heading = f.find("text", page.label_key()).bounds;
            assert!(
                heading.y >= 0.0 && heading.y < 100.0,
                "stale scroll: {page:?}"
            );
            f.scroll(650.0, -3000.0);
            assert_eq!(f.find("list-item", "settings-about").bounds.y, about_y);
        }
        assert_eq!(f.ui.editor.draft.get_untracked(), draft);
    }
}

#[test]
fn settings_body_scroll_reaches_and_operates_bottom_controls() {
    for locale in Locale::ALL {
        {
            let (page, route, key) = (
                Page::DanmakuHistory,
                SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
                "history-archive-chat",
            );
            let mut f = Fixture::new(locale, false, route);
            f.ui.settings_ui.advanced_open.set(true);
            f.session.flush().unwrap();
            assert!(
                f.find("text", key).bounds.y > 480.0,
                "fixture must overflow"
            );
            let target = f.reach(650.0, 480.0, |f| f.find("text", key));
            assert!(target.bounds.y >= 0.0);
            f.scroll(650.0, -3000.0);
            let toggle = f
                .session
                .accessibility_dump()
                .into_iter()
                .filter(|n| {
                    n.role == "switch" && n.bounds.y >= 0.0 && n.bounds.y + n.bounds.height <= 480.0
                })
                .max_by(|a, b| a.bounds.y.total_cmp(&b.bounds.y))
                .unwrap();
            f.click(&toggle);
            f.apply_edits();
            let s = f.ui.chrome.settings.get_untracked();
            // History's lowest switch is the (default-off) saving of viewer
            // chat.
            assert!(s.history.archive.chat);
            f.scroll(650.0, 3000.0);
            let heading = f.find("text", page.label_key()).bounds;
            assert!(heading.y >= 0.0 && heading.y < 100.0);
        }
    }
}

#[test]
fn saved_history_lists_sessions_and_acts_on_the_open_one() {
    use nanatype::archive::{Format, Record, Session, Source, View};
    use nanatype::msg::HistoryMsg;
    for locale in Locale::ALL {
        let mut f = Fixture::new(
            locale,
            false,
            SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
        );
        f.session.flush().unwrap();
        let record = |at: u64, speaker: &str, text: &str| Record {
            at,
            speaker: speaker.into(),
            source: Source::Own,
            platform: None,
            text: text.into(),
            markup: None,
        };
        let mut view = View {
            sessions: vec![
                Session {
                    name: "2026-11-02_213005".into(),
                    lines: 2,
                },
                Session {
                    name: "2026-11-01_200000".into(),
                    lines: 7,
                },
            ],
            ..View::default()
        };
        view.open(
            "2026-11-02_213005".into(),
            vec![
                record(1_762_000_000_000, "七七", "大家晚上好"),
                record(1_762_000_005_000, "七七", "今天玩什么呢"),
            ],
        );
        f.ui.settings_ui.archive.set(Arc::new(view));
        f.session.flush().unwrap();
        let line = f.reach(650.0, 480.0, |f| {
            f.session
                .accessibility_dump()
                .into_iter()
                .find(|n| n.label.as_deref() == Some("今天玩什么呢"))
                .expect("the open session's lines")
        });
        assert!(line.bounds.y >= 0.0);
        let srt = f.reach(650.0, 480.0, |f| {
            f.find("button", "history-saved-export-srt")
        });
        f.click(&srt);
        assert!(
            f.messages()
                .iter()
                .any(|m| matches!(m, Msg::History(HistoryMsg::Export(Format::Srt))))
        );
        // Deleting asks first; the confirming button takes the trigger's place.
        let delete = f.reach(650.0, 480.0, |f| f.find("button", "history-saved-delete"));
        f.click(&delete);
        f.session.flush().unwrap();
        assert!(f.messages().is_empty());
        let sure = f.reach(650.0, 480.0, |f| {
            let label = f.ui.now_t("history-saved-delete");
            f.session
                .accessibility_dump()
                .into_iter()
                .filter(|n| n.role == "button" && n.label.as_deref() == Some(&label))
                .find(|n| n.bounds.width > 0.0)
                .expect("the confirming delete")
        });
        f.click(&sure);
        assert!(f.messages().iter().any(
            |m| matches!(m, Msg::History(HistoryMsg::Delete(name)) if name == "2026-11-02_213005")
        ));
        let view = f.reach(650.0, 480.0, |f| f.find("button", "history-saved-view"));
        f.click(&view);
        assert!(f.messages().iter().any(|m| matches!(
            m,
            Msg::History(HistoryMsg::Open(Some(name))) if name == "2026-11-01_200000"
        )));
    }
}

/// A long session lists its newest page, and earlier pages a click away
/// until the whole session shows.
#[test]
fn saved_history_pages_back_through_a_long_session() {
    use nanatype::archive::{Record, Session, Source, View};
    use nanatype::msg::HistoryMsg;
    let mut f = Fixture::new(
        Locale::EnUs,
        false,
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
    );
    f.session.flush().unwrap();
    let records: Vec<Record> = (0..View::PAGE as u64 + 30)
        .map(|i| Record {
            at: 1_762_000_000_000 + i * 1000,
            speaker: "Nana".into(),
            source: Source::Own,
            platform: None,
            text: format!("line {i}"),
            markup: None,
        })
        .collect();
    let mut view = View {
        sessions: vec![Session {
            name: "2026-11-02_213005".into(),
            lines: records.len(),
        }],
        ..View::default()
    };
    view.open("2026-11-02_213005".into(), records);
    f.ui.settings_ui.archive.set(Arc::new(view.clone()));
    f.session.flush().unwrap();
    let has = |f: &Fixture, text: &str| {
        f.session
            .accessibility_dump()
            .into_iter()
            .any(|n| n.label.as_deref() == Some(text))
    };
    let newest = format!("line {}", View::PAGE + 29);
    assert!(has(&f, &newest));
    assert!(!has(&f, "line 0"));
    let label = f.ui.tr("history-saved-earlier", &[("count", 30u64.into())]);
    let earlier = f.reach(650.0, 480.0, |f| {
        f.session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.role == "button" && n.label.as_deref() == Some(label.as_str()))
            .expect("the earlier lines button")
    });
    f.click(&earlier);
    assert!(
        f.messages()
            .iter()
            .any(|m| matches!(m, Msg::History(HistoryMsg::Earlier)))
    );
    view.earlier();
    f.ui.settings_ui.archive.set(Arc::new(view));
    f.session.flush().unwrap();
    assert!(has(&f, "line 0") && has(&f, &newest));
    assert!(
        !f.session
            .accessibility_dump()
            .into_iter()
            .any(|n| n.label.as_deref() == Some(label.as_str())),
        "nothing earlier left"
    );
}

#[test]
#[cfg(any(windows, target_os = "macos"))]
fn obs_guide_enables_output_before_selecting_the_sender() {
    for locale in Locale::ALL {
        let mut f = Fixture::new(locale, false, SettingsRoute::Stream(StreamTab::Output));
        f.session.flush().unwrap();
        // The wizard names the sender it turns on: Spout on Windows, Syphon on macOS.
        let (enable_key, enabled_key) = if cfg!(windows) {
            ("output-obs-enable", "output-obs-enabled")
        } else {
            ("output-obs-enable-mac", "output-obs-enabled-mac")
        };
        let enable = f.find("button", enable_key);
        let source = f.find(
            "text",
            if cfg!(windows) {
                "output-obs-step-source"
            } else {
                "output-obs-step-syphon-source"
            },
        );
        assert!(enable.bounds.y + enable.bounds.height <= source.bounds.y);
        f.click(&enable);
        f.apply_edits();
        let s = f.ui.chrome.settings.get_untracked();
        assert!(s.output.display.enabled && !s.output.history.enabled);
        assert!(f.find("button", enabled_key).disabled);
    }
}

#[test]
fn skin_preview_fits_settings_through_resizes() {
    for locale in Locale::ALL {
        let mut f = Fixture::new(
            locale,
            false,
            SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        );
        f.session.flush().unwrap();
        let skin = f.ui.display.skin.get_untracked();
        let widths: Vec<_> = [(720, 480), (920, 660), (1280, 800), (720, 480)]
            .into_iter()
            .map(|(w, h)| {
                f.session.set_viewport(w, h, 1.0).unwrap();
                let sample_width = f.preview(w, &skin);
                let preview = f.keyed("skin-preview-stage-column").bounds;
                assert!(sample_width <= preview.width - 24.0 + 0.5);
                // The editor stands beside the list where there is room for
                // both, and under it where there is not.
                let list = f.keyed("anchor:components").bounds;
                let editor = f.keyed("anchor:component-editor").bounds;
                if w == 720 {
                    assert!((editor.x - list.x).abs() < 1.0);
                    assert!(editor.y >= list.y + list.height);
                } else {
                    assert!(editor.x >= list.x + list.width);
                }
                sample_width
            })
            .collect();
        assert!(widths[1] < widths[2], "not responsive: {widths:?}");
        assert!((widths[0] - widths[3]).abs() < 0.5);
    }
}

#[test]
fn live_preview_clock_runs_only_on_an_open_appearance_preview() {
    let f = Fixture::new(
        Locale::ZhCn,
        false,
        SettingsRoute::LookPlayback(LookPlaybackTab::Components),
    );
    assert!(f.ui.chrome.live_preview.get());
    f.ui.settings_ui
        .route
        .set(SettingsRoute::LookPlayback(LookPlaybackTab::Playback));
    assert!(!f.ui.chrome.live_preview.get());
    f.ui.settings_ui
        .route
        .set(SettingsRoute::LookPlayback(LookPlaybackTab::Components));
    assert!(f.ui.chrome.live_preview.get());
    f.ui.input.playbook_open.set(true);
    assert!(!f.ui.chrome.live_preview.get());
    f.ui.input.playbook_open.set(false);
    f.ui.settings_ui.search.set("OBS".into());
    assert!(!f.ui.chrome.live_preview.get());
    f.ui.settings_ui.search.set(String::new());
    assert!(f.ui.chrome.live_preview.get());
}

#[test]
fn builtin_skins_can_be_previewed_and_applied_in_a_narrow_window() {
    for locale in Locale::ALL {
        let mut f = Fixture::new(
            locale,
            false,
            SettingsRoute::LookPlayback(LookPlaybackTab::Components),
        );
        f.ui.settings_ui.skins_library.set(true);
        f.ui.settings_ui.skins_grid.set(false);
        let rows = f.ui.media.skins.get_untracked();
        f.session.flush().unwrap();
        for row in rows.iter() {
            let skin = row.skin.as_ref().expect("builtin skin must load");
            if row.id == f.ui.chrome.settings.get_untracked().skin.id {
                continue;
            }
            let item = f.reach(650.0, 480.0, |f| {
                f.session
                    .accessibility_dump()
                    .into_iter()
                    .find(|n| n.role == "list-item" && n.label.as_deref() == Some(&row.name))
                    .unwrap()
            });
            // Click the swatches, away from the row's action buttons.
            f.session
                .click_xy(
                    item.bounds.x + 35.0,
                    item.bounds.y + item.bounds.height / 2.0,
                )
                .unwrap();
            f.prepare(&row.id);
            f.preview(720, skin);
            // Picking brings the page back with the skin only in its preview.
            let pick = f.reach(650.0, 480.0, |f| f.keyed("skin-use"));
            assert!(pick.bounds.x >= 196.0 && pick.bounds.x + pick.bounds.width <= 720.0);
            let before = f.ui.chrome.settings.get_untracked();
            f.click(&pick);
            f.apply_edits();
            assert_eq!(f.ui.chrome.settings.get_untracked(), before);
            assert!(!f.ui.settings_ui.skins_library.get_untracked());
            f.prepare(&row.id);
            let apply = f.keyed("look-apply");
            assert!(apply.bounds.x + apply.bounds.width <= 720.0);
            assert!(apply.bounds.y + apply.bounds.height <= 480.0);
            f.click(&apply);
            f.apply_edits();
            let s = f.ui.chrome.settings.get_untracked();
            assert_eq!(s.skin.id, row.id);
            // Every builtin skin draws these windows, so none keeps its own.
            assert_eq!(s.overlays.display.skin, None, "{}", row.id);
            assert_eq!(s.overlays.history.skin, None, "{}", row.id);
            f.ui.display
                .skin
                .set(Arc::new(nanatype::skin_theme::prepare(
                    skin,
                    &nanatype::skin_theme::overrides_for(&s, &s.skin.id),
                    &Default::default(),
                    locale.tag(),
                )));
            f.session.flush().unwrap();
            assert!(!f.session.accessibility_dump().iter().any(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("/look-apply"))
            }));
            f.ui.settings_ui.skins_library.set(true);
            f.session.flush().unwrap();
        }
    }
}

#[test]
fn settings_search_covers_sensevoice_comet_tts_and_playbook() {
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    f.ui.settings_ui
        .platform_tab
        .set(nanatype::ui::sources::PlatformTab::Twitch);

    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.session.type_text("sensevoice").unwrap();
    f.session.flush().unwrap();
    let hit = f.reach(650.0, 480.0, |f| {
        f.keyed("settings-search-result-speech-model")
    });
    f.click(&hit);
    common::apply_ui_msgs(f.ui, f.messages());
    f.session.flush().unwrap();
    assert_eq!(
        f.ui.settings_ui.route.get_untracked(),
        SettingsRoute::AssetsVoice(AssetsVoiceTab::Voice)
    );

    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.session.type_text("comet").unwrap();
    f.session.flush().unwrap();
    let hit = f.reach(650.0, 480.0, |f| {
        f.keyed("settings-search-result-comet-port")
    });
    f.click(&hit);
    common::apply_ui_msgs(f.ui, f.messages());
    f.session.flush().unwrap();
    assert_eq!(
        f.ui.settings_ui.route.get_untracked(),
        SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms)
    );
    assert_eq!(
        f.ui.settings_ui.platform_tab.get_untracked(),
        nanatype::ui::sources::PlatformTab::Bilibili
    );
    // 彗星号 is off, so the port is not on the page: it opens at Bilibili's
    // switch instead (the port itself is covered below).
    assert!(!f.ui.settings_ui.advanced_open.get_untracked());

    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.session.type_text("朗读").unwrap();
    f.session.flush().unwrap();
    let _ = f.reach(650.0, 480.0, |f| f.keyed("settings-search-result-tts"));

    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.ui.settings_ui.search.set("玩法指南".into());
    f.session.flush().unwrap();
    let hit = f.reach(650.0, 480.0, |f| f.keyed("settings-search-result-playbook"));
    f.click(&hit);
    f.session.flush().unwrap();
    assert!(f.ui.input.playbook_open.get_untracked());
}

#[test]
fn search_input_color_field_and_size_field_focus_use_neutral_borders() {
    use nana_ui::runtime::view::{IntoView, entity_ref, widget};
    use nana_ui::runtime::{ColorField, SizeField, Stack};
    use nana_ui_core::{ControlSize, InputRecipe, SemanticColorRole};

    // 1. Settings SearchInput outer shell uses BorderStrong + focus_background_mix.
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    let search = f.keyed("settings-search-input");
    f.click(&search);
    f.session.flush().unwrap();
    let search_inner = StableNodeId::new(search.id).unwrap();
    let search_shell = f
        .session
        .document()
        .context()
        .world()
        .parent_id(search_inner)
        .unwrap();
    let search_style = f
        .session
        .document()
        .context()
        .world()
        .node_style(search_shell)
        .unwrap();
    assert_eq!(
        search_style.border_role(),
        Some(SemanticColorRole::BorderStrong)
    );
    assert_ne!(
        search_style.border_role(),
        Some(SemanticColorRole::FocusBorder)
    );
    assert_eq!(
        search_style.interaction.base.background_mix,
        Some(InputRecipe::DEFAULT.field.focus_background_mix)
    );

    // 2. ColorField and SizeField use BorderStrong + focus_background_mix when focused.
    let color_ref = entity_ref::<ColorField>();
    let size_ref = entity_ref::<SizeField>();
    let mut session = common::session().themed(false).mount(480, 240, move || {
        widget(Stack::column(8.0))
            .children((
                nanatype::ui::kit::color_field(
                    nanatype_model::Rgba8::WHITE,
                    Some("Color".into()),
                    || nanatype_model::Rgba8::WHITE,
                )
                .entity_ref(color_ref),
                widget(SizeField::new([480.0, 120.0]).size(ControlSize::Small))
                    .entity_ref(size_ref),
            ))
            .into_any()
    });
    common::settle(&mut session);

    let doc = session.document().document();
    let color_entity = color_ref.get().expect("mounted ColorField");
    let color_hex = session
        .document()
        .context()
        .read(color_entity, |c| c.hex)
        .unwrap()
        .expect("ColorField hex child");
    assert!(
        session
            .document_mut()
            .context_mut()
            .focus_node(doc, color_hex)
            .unwrap()
    );
    common::settle(&mut session);
    let color_style = session
        .document()
        .context()
        .world()
        .node_style(color_entity.stable_id())
        .unwrap();
    assert_eq!(
        color_style.border_role(),
        Some(SemanticColorRole::BorderStrong)
    );
    assert_ne!(
        color_style.border_role(),
        Some(SemanticColorRole::FocusBorder)
    );
    assert_eq!(
        color_style.interaction.base.background_mix,
        Some(InputRecipe::DEFAULT.field.focus_background_mix)
    );

    let size_entity = size_ref.get().expect("mounted SizeField");
    let size_width = session
        .document()
        .context()
        .read(size_entity, |s| s.width)
        .unwrap()
        .expect("SizeField width child");
    assert!(
        session
            .document_mut()
            .context_mut()
            .focus_node(doc, size_width)
            .unwrap()
    );
    common::settle(&mut session);
    let size_style = session
        .document()
        .context()
        .world()
        .node_style(size_entity.stable_id())
        .unwrap();
    assert_eq!(
        size_style.border_role(),
        Some(SemanticColorRole::BorderStrong)
    );
    assert_ne!(
        size_style.border_role(),
        Some(SemanticColorRole::FocusBorder)
    );
    assert_eq!(
        size_style.interaction.base.background_mix,
        Some(InputRecipe::DEFAULT.field.focus_background_mix)
    );
}

/// Open Settings the way `open_settings_target` does, then let the pending
/// reveal run, as the host does after each update.
fn reveal(f: &mut Fixture, anchor: settings::SettingsAnchor) {
    let msg = anchor.open(f.ui);
    assert!(matches!(
        msg,
        Msg::Window(WindowMsg::SettingsTarget { route, advanced })
            if route == anchor.route && advanced == anchor.advanced
    ));
    f.ui.settings_ui.search.set(String::new());
    f.ui.settings_ui.route.set(anchor.route);
    f.ui.settings_ui.advanced_open.set(anchor.advanced);
    for _ in 0..6 {
        f.session.flush().unwrap();
        settings::sync_reveal(f.ui, f.session.document_mut());
    }
    f.session.flush().unwrap();
}

/// The first node labelled with `key`'s text, in reading order.
fn titled(f: &Fixture, key: &str) -> Option<AccessibilityDumpNode> {
    let label = f.ui.now_t(key);
    f.session
        .accessibility_dump()
        .into_iter()
        .find(|n| n.label.as_deref() == Some(label.as_str()) && n.bounds.height > 0.0)
}

fn anchored(f: &Fixture, key: &str) -> Option<AccessibilityDumpNode> {
    let suffix = format!("/{key}");
    f.session.accessibility_dump().into_iter().find(|n| {
        n.bounds.height > 0.0
            && n.agent_path
                .as_deref()
                .is_some_and(|p| p == key || p.ends_with(&suffix))
    })
}

#[test]
fn manage_overlays_opens_the_components_list() {
    let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    // A component's page left open does not hide the list it asks for.
    f.ui.settings_ui
        .component
        .set(Some(nanatype::windows::OverlayId::History));
    reveal(&mut f, settings::SettingsAnchor::CUSTOM_OVERLAYS);
    assert!(f.ui.settings_ui.component.get_untracked().is_none());
    let shown = titled(&f, "components-in-use").unwrap().bounds;
    assert!(
        shown.y >= 56.0 && shown.y + shown.height <= 480.0,
        "section scrolled into view: {shown:?}"
    );
    assert!(f.ui.settings_ui.reveal.get_untracked().is_none());

    // A request for a page the user already left is dropped, not replayed later.
    let _ = settings::SettingsAnchor::CUSTOM_OVERLAYS.open(f.ui);
    f.ui.settings_ui
        .route
        .set(SettingsRoute::LookPlayback(LookPlaybackTab::Playback));
    f.session.flush().unwrap();
    settings::sync_reveal(f.ui, f.session.document_mut());
    assert!(f.ui.settings_ui.reveal.get_untracked().is_none());
}

#[test]
fn input_window_switches_live_in_general_not_skin_components() {
    let general = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
    assert!(titled(&general, "windows-input").is_some());
    for key in ["windows-visible", "windows-on-top"] {
        let label = general.ui.now_t(key);
        assert!(
            general
                .session
                .accessibility_dump()
                .iter()
                .any(|n| n.role == "switch" && n.label.as_deref() == Some(label.as_str())),
            "General is missing {key}"
        );
    }

    let components = Fixture::new(
        Locale::ZhCn,
        false,
        SettingsRoute::LookPlayback(LookPlaybackTab::Components),
    );
    assert!(titled(&components, "windows-input").is_none());
}

#[test]
fn one_page_edits_the_whole_skin_and_every_component() {
    use nanatype::windows::OverlayId;
    let mut f = Fixture::new(
        Locale::ZhCn,
        false,
        SettingsRoute::LookPlayback(LookPlaybackTab::Components),
    );
    f.session.set_viewport(1000, 900, 1.0).unwrap();
    f.session.flush().unwrap();
    // The whole skin is selected first, with the one way to another skin.
    assert!(f.keyed("skin-preview").bounds.height > 0.0);
    f.keyed("skin-library-open");
    f.keyed("skin-palette-text");

    // Its two switches work from the list, at once and without opening it.
    let output = f.keyed("component-output-display");
    f.click(&output);
    f.apply_edits();
    assert!(f.ui.chrome.settings.get_untracked().output.display.enabled);
    let visible =
        f.ui.chrome
            .settings
            .get_untracked()
            .overlays
            .display
            .visible;
    let window = f.keyed("component-visible-display");
    f.click(&window);
    f.apply_edits();
    assert_eq!(
        f.ui.chrome
            .settings
            .get_untracked()
            .overlays
            .display
            .visible,
        !visible
    );
    assert!(f.ui.settings_ui.component.get_untracked().is_none());

    // Selecting a component shows its settings beside the same list.
    let row = f.keyed("component-select-display");
    f.session
        .click_xy(row.bounds.x + 24.0, row.bounds.y + 12.0)
        .unwrap();
    f.session.flush().unwrap();
    assert_eq!(
        f.ui.settings_ui.component.get_untracked(),
        Some(OverlayId::Display)
    );
    f.keyed("component-template");
    f.keyed("component-select-history");

    // What changes the picture waits; one button applies it, one drops it.
    let before = f.ui.chrome.settings.get_untracked();
    let single = |f: &Fixture| {
        nanatype::ui::preview::set_template(
            *f.ui,
            &OverlayId::Display,
            Some(nanatype_template::TEMPLATE_SUBTITLE_LINE.into()),
        );
    };
    single(&f);
    f.session.flush().unwrap();
    assert_eq!(f.ui.chrome.settings.get_untracked(), before);
    let discard = f.keyed("look-discard");
    f.click(&discard);
    f.apply_edits();
    assert_eq!(f.ui.chrome.settings.get_untracked(), before);
    assert!(common::maybe_keyed(&f.session, "look-apply-bar").is_none());
    single(&f);
    f.session.flush().unwrap();
    let apply = f.keyed("look-apply");
    f.click(&apply);
    f.apply_edits();
    assert!(nanatype::windows::display_single_line(
        &f.ui.chrome.settings.get_untracked()
    ));
    assert!(common::maybe_keyed(&f.session, "look-apply-bar").is_none());
}

#[test]
fn components_are_added_from_a_page_of_their_own() {
    let mut f = Fixture::new(
        Locale::ZhCn,
        false,
        SettingsRoute::LookPlayback(LookPlaybackTab::Components),
    );
    f.session.set_viewport(1000, 1600, 1.0).unwrap();
    f.session.flush().unwrap();
    let add = f.keyed("components-add");
    f.click(&add);
    f.session.flush().unwrap();
    let clock = f.keyed("component-add-scene-nanatype.clock");
    f.click(&clock);
    f.apply_edits();
    assert_eq!(
        f.ui.chrome.settings.get_untracked().overlays.custom.len(),
        1
    );
    let danmaku = f.keyed("component-add-danmaku");
    f.click(&danmaku);
    f.apply_edits();
    assert!(f.ui.chrome.settings.get_untracked().history.chat.separate);
    assert!(!f.ui.settings_ui.component_add.get_untracked());
    assert_eq!(
        f.ui.settings_ui.component.get_untracked(),
        Some(nanatype::windows::OverlayId::Danmaku)
    );
    // Added already: listed, but not to be added again.
    f.ui.settings_ui.component_add.set(true);
    f.session.flush().unwrap();
    assert!(f.keyed("component-add-danmaku").disabled);
}

#[test]
fn obs_wizard_window_capture_opens_scrolled_to_capture_background() {
    let mut f = Fixture::new(
        Locale::ZhCn,
        false,
        SettingsRoute::Stream(StreamTab::Output),
    );
    reveal(&mut f, settings::SettingsAnchor::WINDOW_CAPTURE);
    let shown = titled(&f, "windows-background").unwrap().bounds;
    assert!(
        shown.y >= 56.0 && shown.y + shown.height <= 480.0,
        "capture background in view: {shown:?}"
    );
}

#[test]
fn every_search_result_opens_scrolled_to_its_setting() {
    let mut missing = Vec::new();
    for locale in [Locale::ZhCn, Locale::EnUs] {
        for id in settings::search_result_ids() {
            let mut f = Fixture::new(locale, false, SettingsRoute::General);
            let anchor = settings::open_search_result(f.ui, id).unwrap();
            reveal(&mut f, anchor);
            let anchor_key = anchor.anchor_key();
            if !in_view(&f, &anchor_key) {
                let at = anchored(&f, &anchor_key).map(|n| n.bounds);
                missing.push(format!("{locale:?} {id} ({anchor_key}): {at:?}"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "not scrolled into view:\n{}",
        missing.join("\n")
    );
}

fn in_view(f: &Fixture, anchor_key: &str) -> bool {
    anchored(f, anchor_key)
        .is_some_and(|n| n.bounds.y >= 0.0 && n.bounds.y + n.bounds.height.min(48.0) <= 480.0)
}

#[test]
fn comet_port_result_opens_at_the_port_or_what_turns_it_on() {
    use nanatype::ui::sources::PlatformTab;
    use nanatype_settings::BilibiliSource;
    let open = |edit: &dyn Fn(&mut Settings), tab: PlatformTab| {
        let mut f = Fixture::new(Locale::ZhCn, false, SettingsRoute::General);
        f.ui.chrome.settings.update(|s| edit(Arc::make_mut(s)));
        f.ui.settings_ui.platform_tab.set(tab);
        let anchor = settings::open_search_result(f.ui, "comet-port").unwrap();
        reveal(&mut f, anchor);
        let shown = in_view(&f, &anchor.anchor_key());
        (
            anchor.anchor_id,
            anchor.advanced,
            shown,
            f.ui.settings_ui.platform_tab.get_untracked(),
        )
    };
    // Bilibili off: its switch, on the Bilibili tab (not Twitch's).
    assert_eq!(
        open(&|_| {}, PlatformTab::Twitch),
        ("int-bili", false, true, PlatformTab::Bilibili)
    );
    // On, reading an OBS link: the source choice.
    let link = |s: &mut Settings| s.integrations.bilibili.enabled = true;
    assert_eq!(
        open(&link, PlatformTab::Bilibili),
        ("int-bili-source", false, true, PlatformTab::Bilibili)
    );
    // Reading 彗星号: the port itself, under Advanced.
    let comet = |s: &mut Settings| {
        s.integrations.bilibili.enabled = true;
        s.integrations.bilibili.source = BilibiliSource::Comet;
    };
    assert_eq!(
        open(&comet, PlatformTab::Bilibili),
        ("comet-port", true, true, PlatformTab::Bilibili)
    );
    // On the other platforms' tab: its 彗星号 switch, then the port.
    assert_eq!(
        open(&|_| {}, PlatformTab::Other),
        ("int-comet-other", false, true, PlatformTab::Other)
    );
    let other = |s: &mut Settings| s.integrations.comet.other_platforms = true;
    assert_eq!(
        open(&other, PlatformTab::Other),
        ("comet-port", true, true, PlatformTab::Other)
    );
}

#[test]
fn lyrics_display_mode_writes_prefixed_template_ids_and_resolves() {
    let mut f = Fixture::new(
        Locale::ZhCn,
        false,
        SettingsRoute::Stream(StreamTab::Lyrics),
    );
    f.session.flush().unwrap();

    let halo = f.registry.load(nanatype_skin::DEFAULT_SKIN).unwrap().skin;

    let find_label = |fx: &Fixture, key: &str| {
        let label = fx.ui.now_t(key);
        fx.session
            .accessibility_dump()
            .into_iter()
            .find(|n| n.label.as_deref() == Some(label.as_str()) && n.bounds.height > 0.0)
            .unwrap_or_else(|| panic!("missing lyrics option {key} ({label})"))
    };

    let now_playing = f.reach(450.0, 480.0, |fx| {
        find_label(fx, "lyrics-display-mode-now-playing")
    });
    f.click(&now_playing);
    f.apply_edits();
    assert_eq!(
        f.ui.chrome
            .settings
            .get_untracked()
            .overlays
            .lyrics
            .template
            .as_deref(),
        Some(nanatype_template::TEMPLATE_NOW_PLAYING)
    );
    assert!(
        nanatype_skin::resolve_template(nanatype_template::TEMPLATE_NOW_PLAYING, &halo, None)
            .is_some()
    );

    let lyrics_card = f.reach(450.0, 480.0, |fx| {
        find_label(fx, "lyrics-display-mode-lyrics")
    });
    f.click(&lyrics_card);
    f.apply_edits();
    assert_eq!(
        f.ui.chrome
            .settings
            .get_untracked()
            .overlays
            .lyrics
            .template
            .as_deref(),
        Some(nanatype_template::TEMPLATE_LYRICS)
    );
    assert!(
        nanatype_skin::resolve_template(nanatype_template::TEMPLATE_LYRICS, &halo, None).is_some()
    );
}
