//! The default capture: every window and settings page.

use super::*;

/// Every window, page and state, in the order the review reads them.
pub fn capture(scene: &Scene, out: &std::path::Path, iw: u32, ih: u32) {
    blivechat(scene, out);
    overlays(scene, out);
    completion(scene, out, iw, ih);
    settings_pages(scene, out);
    empty_input(scene, out, iw, ih);
    links(scene, out);
}

/// The Bilibili page with each source (a blivechat room joined by room
/// number, a LAPLACE bridge with a saved token, 彗星号), then the other
/// platforms' page.
fn blivechat(scene: &Scene, out: &std::path::Path) {
    use nanatype::ui::sources::PlatformTab;
    use nanatype_chat::blive::BliveStatus;
    use nanatype_settings::{BilibiliLink, BilibiliSource, BliveRoomKind};
    let ui = scene.ui;
    let theme = &scene.theme;
    let before_settings = ui.chrome.settings.get_untracked();
    let before_chat = ui.chat.source.get_untracked();
    let before_route = ui.settings_ui.route.get_untracked();
    let before_tab = ui.settings_ui.platform_tab.get_untracked();
    ui.settings_ui
        .route
        .set(settings::SettingsRoute::DanmakuHistory(
            settings::DanmakuHistoryTab::Platforms,
        ));
    let locale = ui.chrome.locale.get_untracked();
    let shoot = |name: &'static str| {
        shot(name, out, 920, 1100, theme.clone(), |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || settings::settings_window(ui))
                .unwrap();
        });
    };
    let shows = |s: nanatype_settings::Settings| {
        let mut chat = (*before_chat).clone();
        let i = &s.integrations;
        let mut blive = BliveFeedState {
            status: BliveStatus::Connected,
            secret_saved: false,
            ..Default::default()
        };
        (blive.text, blive.link) = link_text::blivechat(locale, i, &blive);
        let mut laplace = BliveFeedState {
            status: BliveStatus::Connected,
            secret_saved: true,
            ..Default::default()
        };
        (laplace.text, laplace.link) = link_text::laplace(locale, i, &laplace);
        let mut comet = BliveFeedState {
            status: BliveStatus::Connected,
            secret_saved: false,
            ..Default::default()
        };
        (comet.text, comet.link) = link_text::comet(locale, i, &comet);
        *chat.get_mut(BliveFeedKind::Blivechat) = blive;
        *chat.get_mut(BliveFeedKind::Laplace) = laplace;
        *chat.get_mut(BliveFeedKind::Comet) = comet;
        assert_consistent(
            &s,
            &ui.status.links.get_untracked(),
            &ui.status.output.get_untracked(),
            &chat,
        );
        ui.chrome.settings.set(Arc::new(s));
        ui.chat.source.set(Arc::new(chat));
    };
    ui.settings_ui.platform_tab.set(PlatformTab::Bilibili);
    for (name, source, link) in [
        (
            "blive-settings",
            BilibiliSource::Link,
            BilibiliLink::Blivechat,
        ),
        (
            "laplace-settings",
            BilibiliSource::Link,
            BilibiliLink::Laplace,
        ),
        (
            "comet-settings",
            BilibiliSource::Comet,
            BilibiliLink::Blivechat,
        ),
    ] {
        let mut s = (*before_settings).clone();
        let i = &mut s.integrations;
        i.set_chat_source(nanatype_settings::ChatSource::Bilibili, true);
        i.bilibili.source = source;
        i.bilibili.link = link;
        i.blivechat.room_kind = BliveRoomKind::RoomId;
        i.blivechat.room_id = "21452505".into();
        shows(s);
        shoot(name);
    }
    ui.settings_ui.platform_tab.set(PlatformTab::Other);
    let mut s = (*before_settings).clone();
    s.integrations
        .set_chat_source(nanatype_settings::ChatSource::OtherPlatforms, true);
    shows(s);
    shoot("other-platforms-settings");
    ui.chrome.settings.set(before_settings);
    ui.chat.source.set(before_chat);
    ui.settings_ui.route.set(before_route);
    ui.settings_ui.platform_tab.set(before_tab);
}

/// The toolbar's sheets, the history window and the chat panel.
fn overlays(scene: &Scene, out: &std::path::Path) {
    let ui = scene.ui;
    let theme = &scene.theme;
    let skin = &scene.skin;
    // The toolbar's `?` sheet as its popover shows it.
    shot(
        "input-cheatsheet",
        out,
        620,
        500,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || {
                    nana_ui::runtime::view::widget(
                        nana_ui::runtime::Stack::column(0.0)
                            .padding(8.0)
                            .surface(nana_ui_core::SemanticColorRole::Surface),
                    )
                    .children(input::cheat_sheet(ui))
                })
                .unwrap();
        },
    );
    // The sidebar's sticker and control panels.
    for (name, panel) in [
        ("input-stickers", input::sticker_panel as fn(_) -> _),
        ("input-controls", input::controls_panel),
    ] {
        shot(name, out, 320, 560, theme.clone(), |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || {
                    nana_ui::runtime::view::widget(
                        nana_ui::runtime::Stack::fill_column(0.0)
                            .padding(8.0)
                            .surface(nana_ui_core::SemanticColorRole::Subtle),
                    )
                    .children(panel(ui))
                })
                .unwrap();
        });
    }
    shot(
        "history",
        out,
        skin.history.width as u32,
        skin.history.height as u32,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || nanatype::ui::scene::history_window(ui))
                .unwrap();
        },
    );
    // The newest rows alone: the quoted chat message and the reply that
    // quotes it and @-mentions the viewer, unclipped at the list's foot.
    // The box has cleared, so skins that hide the line still on it (the
    // echo_* logs, `hide_latest`) list the reply too.
    let all_rows = ui.history.rows_raw.get_untracked();
    ui.history.rows_raw.set(Arc::new(
        all_rows[all_rows.len().saturating_sub(3)..].to_vec(),
    ));
    let on_screen = ui.display.display.get_untracked();
    ui.display
        .display
        .set(Arc::new(nanatype_core::DisplayView::empty(
            nanatype_model::Entrance {
                kind: nanatype_model::EntranceKind::None,
                ms: 0,
            },
        )));
    shot(
        "history-reply",
        out,
        skin.history.width as u32,
        skin.history.height as u32,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || nanatype::ui::scene::history_window(ui))
                .unwrap();
        },
    );
    ui.history.rows_raw.set(all_rows);
    ui.display.display.set(on_screen);
    shot("chat", out, 400, 640, theme.clone(), |doc, id| {
        doc.context_mut()
            .mount_view_root(id, move || danmaku::chat_panel(ui))
            .unwrap();
    });
    let mut card_settings = (*ui.chrome.settings.get_untracked()).clone();
    card_settings.integrations.chat.panel_style = nanatype_settings::ChatPanelStyle::History;
    ui.chrome.settings.set(Arc::new(card_settings));
    shot("chat-cards", out, 400, 640, theme.clone(), |doc, id| {
        doc.context_mut()
            .mount_view_root(id, move || danmaku::chat_panel(ui))
            .unwrap();
    });
}

/// Every settings page, the first-run guide, About's fonts and the skin list.
fn settings_pages(scene: &Scene, out: &std::path::Path) {
    let ui = scene.ui;
    let theme = &scene.theme;
    let settings = &scene.settings;
    ui.chrome.settings.set(Arc::new(settings.clone()));
    // The Packages page lists the built-in package, as the app does once
    // its background listing lands.
    ui.plugins
        .packages
        .set(Arc::new(nanatype::plugins::package_rows(
            &nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION")),
        )));
    for page in settings::Page::ALL {
        ui.settings_ui.route.set(page.default_route());
        shot(
            &format!("settings-{page:?}"),
            out,
            920,
            660,
            theme.clone(),
            |doc, id| {
                doc.context_mut()
                    .mount_view_root(id, move || settings::settings_window(ui))
                    .unwrap();
            },
        );
    }
    // About's "Open-source fonts" panel, as it opens under its row.
    shot(
        "settings-About-fonts",
        out,
        760,
        380,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || {
                    nana_ui::runtime::view::widget(
                        nana_ui::runtime::Stack::column(0.0)
                            .surface(nana_ui_core::SemanticColorRole::Surface),
                    )
                    .children(settings::font_licence_panel(ui))
                })
                .unwrap();
        },
    );

    // Pages taller than the window, whole: the skin grid and the history
    // page's last row.
    for (page, route, h) in [
        (
            settings::Page::LookPlayback,
            settings::SettingsRoute::LookPlayback(settings::LookPlaybackTab::Components),
            1700,
        ),
        (
            settings::Page::DanmakuHistory,
            settings::SettingsRoute::DanmakuHistory(settings::DanmakuHistoryTab::History),
            1100,
        ),
        (settings::Page::About, settings::SettingsRoute::About, 1600),
    ] {
        ui.settings_ui.route.set(route);
        shot(
            &format!("settings-{page:?}-full"),
            out,
            920,
            h,
            theme.clone(),
            |doc, id| {
                doc.context_mut()
                    .mount_view_root(id, move || settings::settings_window(ui))
                    .unwrap();
            },
        );
    }
    // With `NANATYPE_SNAPSHOT_TALL=1`, every page whole: for reviewing a page's layout top to bottom.
    if std::env::var_os("NANATYPE_SNAPSHOT_TALL").is_some() {
        let mut done = settings.clone();
        done.general.onboarding_done = true;
        ui.chrome.settings.set(Arc::new(done));
        for page in settings::Page::ALL {
            ui.settings_ui.route.set(page.default_route());
            shot(
                &format!("settings-{page:?}-tall"),
                out,
                920,
                2400,
                theme.clone(),
                |doc, id| {
                    doc.context_mut()
                        .mount_view_root(id, move || settings::settings_window(ui))
                        .unwrap();
                },
            );
        }
        ui.chrome.settings.set(Arc::new(settings.clone()));
    }
    // The skin library, the page under LookPlayback: as cards whole, then as a
    // list (the view switch's other state), in the window and whole.
    ui.settings_ui
        .route
        .set(settings::SettingsRoute::LookPlayback(
            settings::LookPlaybackTab::Components,
        ));
    ui.settings_ui.skins_library.set(true);
    shot(
        "settings-SkinsLibrary-full",
        out,
        920,
        1700,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || settings::settings_window(ui))
                .unwrap();
        },
    );
    ui.settings_ui.skins_grid.set(false);
    for (name, h) in [
        ("settings-Skins-list", 660),
        ("settings-Skins-list-full", 1900),
    ] {
        shot(name, out, 920, h, theme.clone(), |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || settings::settings_window(ui))
                .unwrap();
        });
    }
    ui.settings_ui.skins_grid.set(true);
    ui.settings_ui.skins_library.set(false);

    // Skins & components: the whole skin selected, then the dialogue's and a
    // scene's groups of settings, the page as narrow as it gets with an
    // unapplied change, and the page that adds a component.
    let mut with_components = settings.clone();
    with_components.lyrics.enabled = true;
    with_components
        .overlays
        .custom
        .push(nanatype_settings::SceneOverlayConfig {
            id: "scene-1".into(),
            overlay: nanatype_settings::OverlaySettings {
                template: Some(nanatype_template::TEMPLATE_NOW_PLAYING.into()),
                ..Default::default()
            },
            ..Default::default()
        });
    ui.chrome.settings.set(Arc::new(with_components));
    ui.settings_ui
        .route
        .set(settings::SettingsRoute::LookPlayback(
            settings::LookPlaybackTab::Components,
        ));
    use nanatype::windows::OverlayId;
    use settings::EditTab;
    let scene = OverlayId::Custom("scene-1".into());
    for (name, component, tab, w, h) in [
        ("Components", None, EditTab::Look, 920, 660),
        ("Components-effects", None, EditTab::Effects, 1280, 800),
        (
            "Component-Display",
            Some(OverlayId::Display),
            EditTab::Template,
            920,
            900,
        ),
        (
            "Component-Display-look",
            Some(OverlayId::Display),
            EditTab::Look,
            920,
            900,
        ),
        (
            "Component-Display-window",
            Some(OverlayId::Display),
            EditTab::Window,
            920,
            900,
        ),
        (
            "Component-Scene",
            Some(scene.clone()),
            EditTab::Template,
            920,
            900,
        ),
        ("Component-narrow", Some(scene), EditTab::Look, 720, 1200),
    ] {
        ui.settings_ui.component.set(component);
        ui.settings_ui.edit_tab.set(tab);
        if name == "Component-narrow" {
            nanatype::ui::preview::set_template(
                *ui,
                &OverlayId::Display,
                Some(nanatype_template::TEMPLATE_SUBTITLE_LINE.into()),
            );
        }
        shot(
            &format!("settings-{name}"),
            out,
            w,
            h,
            theme.clone(),
            |doc, id| {
                doc.context_mut()
                    .mount_view_root(id, move || settings::settings_window(ui))
                    .unwrap();
            },
        );
    }
    nanatype::ui::preview::discard(*ui);
    ui.settings_ui.component_add.set(true);
    shot(
        "settings-Component-add",
        out,
        920,
        1100,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || settings::settings_window(ui))
                .unwrap();
        },
    );
    ui.settings_ui.component_add.set(false);
    ui.settings_ui.component.set(None);
    ui.chrome.settings.set(Arc::new(settings.clone()));
}

/// The input window with nothing typed.
/// The `@` / `/` list open over the input window: the commands with their
/// kinds, a command's arguments, and the chatters.
fn completion(scene: &Scene, out: &std::path::Path, iw: u32, ih: u32) {
    use nanatype::completion::{self, CompletionView, Trigger};
    let ui = scene.ui;
    let theme = &scene.theme;
    let before_draft = ui.editor.draft.get_untracked();
    let chat = ui.chat.messages.get_untracked();
    // Sound effects to list, for a skin that ships none.
    let mut skin = (*scene.skin).clone();
    if skin.sounds.se.is_empty() {
        for name in ["applause", "laugh", "pop"] {
            skin.sounds.se.insert(name.into(), format!("{name}.ogg"));
        }
    }
    let cases = [
        ("input-complete-commands", "今天 /", Trigger::Command, ""),
        ("input-complete-se", "今天 /se ", Trigger::Command, "se "),
        (
            "input-complete-se-typed",
            "今天 /se la 0.5",
            Trigger::Command,
            "se la 0.5",
        ),
        (
            "input-complete-wait",
            "今天 /wait ",
            Trigger::Command,
            "wait ",
        ),
        ("input-complete-users", "谢谢 @", Trigger::Mention, ""),
        (
            "input-complete-long",
            "第一行\n第二行写得长一点，看看列表跟着哪里\n最后一行 /",
            Trigger::Command,
            "",
        ),
    ];
    let before_settings = ui.chrome.settings.get_untracked();
    let preview = Arc::new((*before_settings).clone());
    // The same list over the scaled skin preview.
    let previewed = [("input-complete-preview", "今天 /", Trigger::Command, "")];
    for (i, (name, draft, trigger, needle)) in cases.into_iter().chain(previewed).enumerate() {
        ui.chrome.settings.set(if i < cases.len() {
            before_settings.clone()
        } else {
            preview.clone()
        });
        let items = match trigger {
            Trigger::Command => {
                completion::commands(&skin, Default::default(), needle, scene.locale)
            }
            Trigger::Mention => completion::users(
                chat.iter().rev().map(|m| (m.platform, &m.user)),
                needle,
                scene.locale,
            ),
            Trigger::Phrase => {
                completion::phrases(&before_settings.assets.phrases, needle, scene.locale)
            }
        };
        ui.editor.draft.set(Arc::new(Document::plain(draft)));
        ui.input.completion.set(Some(Arc::new(CompletionView {
            trigger,
            start: match trigger {
                Trigger::Phrase => draft.rfind([' ', '\n']).map_or(0, |i| i + 1),
                _ => draft.rfind([' ', '/', '@']).map_or(0, |i| i + 1),
            },
            first: 0,
            items: items.into_iter().take(completion::MAX_ITEMS).collect(),
            selected: 0,
            chosen: false,
        })));
        if let Ok(views) = std::env::var("NANATYPE_SNAPSHOT_VIEWS")
            && !views.split(',').any(|view| view.trim() == name)
        {
            continue;
        }
        // Seed completion_at before mounting so iteration 0 starts shown without
        // waiting on an unadvanced enter transition, then settle after layout.
        ui.input.completion_at.set(Some([0.0, 0.0]));
        // Placed as the host places it, from the editor's laid-out text: a
        // second pass once the list knows its own size.
        let id = DocumentId::new(1).unwrap();
        let mut doc = crate::document(id);
        let _ = doc.context_mut().set_theme_tokens(theme.clone());
        let (_, (editor, _)) = doc
            .context_mut()
            .mount_view_root(id, move || input::input_window(ui))
            .unwrap();
        let mut session = RuntimeAgentSession::new_scaled(doc, iw, ih, 1.0).unwrap();
        session.set_gpu_renderers(nanatype::ui::effects::renderers());
        session.flush().unwrap();
        for _ in 0..2 {
            let at = input::completion::anchor(
                ui,
                session.document().context().world(),
                editor.stable_id(),
            );
            ui.input.completion_at.set(at.map(|a| a.at));
            session.flush().unwrap();
        }
        match session.screenshot_png(out.join(format!("{name}.png"))) {
            Ok(stats) => println!("{name}: {stats:?}"),
            Err(e) => panic!("{name}: {e:?}"),
        }
    }
    ui.chrome.settings.set(before_settings);
    ui.input.completion.set(None);
    ui.input.completion_at.set(None);
    ui.editor.draft.set(before_draft);
}

fn empty_input(scene: &Scene, out: &std::path::Path, iw: u32, ih: u32) {
    let ui = scene.ui;
    let theme = &scene.theme;
    // An empty draft shows the editor's placeholder.
    ui.editor.draft.set(Arc::new(Document::new()));
    ui.editor.value.set(nana_ui_core::RichText::new(""));
    ui.chat.reply.set(None);
    shot("input-empty", out, iw, ih, theme.clone(), |doc, id| {
        doc.context_mut()
            .mount_view_root(id, move || input::input_window(ui))
            .unwrap();
    });
    // The footer's status badges: a line waiting its turn, then mirror mode.
    let before_queued = ui.status.queued.get_untracked();
    let before_settings = ui.chrome.settings.get_untracked();
    ui.status.queued.set(2);
    shot("input-queued", out, iw, ih, theme.clone(), |doc, id| {
        doc.context_mut()
            .mount_view_root(id, move || input::input_window(ui))
            .unwrap();
    });
    ui.status.queued.set(before_queued);
    let mut mirror = (*before_settings).clone();
    mirror.general.input_mode = nanatype_settings::InputMode::Mirror;
    ui.chrome.settings.set(Arc::new(mirror));
    shot("input-mirror", out, iw, ih, theme.clone(), |doc, id| {
        doc.context_mut()
            .mount_view_root(id, move || input::input_window(ui))
            .unwrap();
    });
    ui.chrome.settings.set(before_settings);
}

/// The link pages with every link on, as the clients report it.
fn links(scene: &Scene, out: &std::path::Path) {
    let ui = scene.ui;
    let theme = &scene.theme;
    let settings = &scene.settings;
    let locale = scene.locale;
    // The same two pages with every link switched on, one in each state.
    // The states come from the clients' own reports, turned into text the
    // way the app does, so the pages read in the shot's language.
    let mut on = settings.clone();
    on.integrations.vts.enabled = true;
    on.integrations.nanalive.enabled = true;
    on.integrations.osc.enabled = true;
    on.integrations.websocket.enabled = true;
    on.output.display.enabled = true;
    on.output.history.enabled = true;
    let (links, outputs) = reported(
        locale,
        &[
            BridgeStatus::NeedsToken(Sink::Vts),
            BridgeStatus::NeedsToken(Sink::NanaLive),
            BridgeStatus::Connecting(Sink::Osc),
            BridgeStatus::Connected(Sink::WebSocket),
            BridgeStatus::Clients(2),
        ],
        [
            WindowOutputStatus::Active {
                extent: [1920, 1080],
                native: true,
            },
            WindowOutputStatus::NativeUnavailable {
                reason: "no GPU".into(),
            },
        ],
    );
    assert_consistent(&on, &links, &outputs, &ui.chat.source.get_untracked());
    ui.chrome.settings.set(Arc::new(on));
    ui.status.links.set(Arc::new(links));
    ui.status.output.set(Arc::new(outputs));
    for (page, subtab, route) in [
        (
            settings::Page::Stream,
            1,
            settings::SettingsRoute::Stream(settings::StreamTab::Integrations),
        ),
        (
            settings::Page::Stream,
            0,
            settings::SettingsRoute::Stream(settings::StreamTab::Output),
        ),
    ] {
        ui.settings_ui.route.set(route);
        shot(
            &format!("settings-{page:?}-{subtab}-on"),
            out,
            920,
            1100,
            theme.clone(),
            |doc, id| {
                doc.context_mut()
                    .mount_view_root(id, move || settings::settings_window(ui))
                    .unwrap();
            },
        );
    }

    // OBS linked: the display follows a box past 1080p, the history's
    // source has no box yet.
    let mut on = (*ui.chrome.settings.get_untracked()).clone();
    on.output.obs.enabled = true;
    on.output.display.obs_source = "NanaType Display".into();
    on.output.history.obs_source = "NanaType History".into();
    on.output.history.size = Some([1280, 720]);
    let obs = |name: &str, bounds: Option<[f64; 2]>| nanatype_bridge::obs::ObsItem {
        id: 1,
        source: name.into(),
        kind: "spout_capture".into(),
        group: false,
        transform: nanatype_bridge::obs::Transform {
            size: [960.0, 320.0],
            bounds,
        },
    };
    let state = nanatype::app::obs::State {
        status: nanatype_bridge::obs::ObsStatus::Connected,
        scene: Some(Arc::new(nanatype_bridge::obs::ObsScene {
            name: "直播".into(),
            items: vec![
                obs("NanaType Display", Some([2560.0, 854.0])),
                obs("NanaType History", None),
            ],
        })),
        scenes: vec!["直播".into()],
        password_saved: true,
    };
    let mut links = (*ui.status.links.get_untracked()).clone();
    links.obs = LinkState::Connected(nanatype::ui::I18N.tr_in(
        locale,
        "obs-status-connected",
        &[("scene", "直播".into())],
    ));
    ui.status.obs.set(Arc::new(state));
    ui.chrome.settings.set(Arc::new(on));
    ui.status.links.set(Arc::new(links));
    ui.settings_ui
        .route
        .set(settings::SettingsRoute::Stream(settings::StreamTab::Output));
    shot(
        "settings-Output-obs",
        out,
        920,
        1500,
        theme.clone(),
        |doc, id| {
            doc.context_mut()
                .mount_view_root(id, move || settings::settings_window(ui))
                .unwrap();
        },
    );
    ui.status
        .obs
        .set(Arc::new(nanatype::app::obs::State::default()));

    // VTube Studio authorised with a model's hotkeys listed (one mapped by
    // hand), and quick phrases with a hotkey.
    let mut on = (*ui.chrome.settings.get_untracked()).clone();
    on.integrations
        .vts
        .expressions
        .insert("blush".into(), "hk-3".into());
    on.assets.phrases = vec![
        nanatype_settings::QuickPhrase {
            label: "开场".into(),
            markup: "大家好，我是[b]{speaker}[/b]！".into(),
            send: true,
            hotkey: Some(nanatype_settings::Hotkey {
                alt: true,
                ..nanatype_settings::Hotkey::ctrl("Digit1")
            }),
        },
        nanatype_settings::QuickPhrase {
            label: "感谢".into(),
            markup: "谢谢[wave]大家[/wave]～".into(),
            send: false,
            hotkey: None,
        },
    ];
    // The other links stay on, and say so.
    let (mut links, outputs) = reported(
        locale,
        &[
            BridgeStatus::Connected(Sink::Vts),
            BridgeStatus::Connected(Sink::NanaLive),
            BridgeStatus::Connected(Sink::Osc),
            BridgeStatus::Connected(Sink::WebSocket),
            BridgeStatus::Clients(1),
        ],
        [
            WindowOutputStatus::Active {
                extent: [1920, 1080],
                native: true,
            },
            WindowOutputStatus::Active {
                extent: [420, 560],
                native: true,
            },
        ],
    );
    links.vts_hotkeys = vec![
        ("hk-1".into(), "Smile".into()),
        ("hk-2".into(), "Angry Face".into()),
        ("hk-3".into(), "Heart Eyes".into()),
    ];
    links.nanalive_hotkeys = vec![
        ("exp-smile".into(), "Smile".into()),
        ("perf-1a2b".into(), "Wave".into()),
    ];
    assert_consistent(&on, &links, &outputs, &ui.chat.source.get_untracked());
    ui.chrome.settings.set(Arc::new(on));
    ui.status.links.set(Arc::new(links));
    ui.status.output.set(Arc::new(outputs));
    for (page, subtab, route) in [
        (
            settings::Page::Stream,
            1,
            settings::SettingsRoute::Stream(settings::StreamTab::Integrations),
        ),
        (
            settings::Page::AssetsVoice,
            0,
            settings::SettingsRoute::AssetsVoice(settings::AssetsVoiceTab::Stickers),
        ),
        (
            settings::Page::AssetsVoice,
            1,
            settings::SettingsRoute::AssetsVoice(settings::AssetsVoiceTab::Phrases),
        ),
    ] {
        ui.settings_ui.route.set(route);
        shot(
            &format!("settings-{page:?}-{subtab}-filled"),
            out,
            920,
            1100,
            theme.clone(),
            |doc, id| {
                doc.context_mut()
                    .mount_view_root(id, move || settings::settings_window(ui))
                    .unwrap();
            },
        );
    }
}
