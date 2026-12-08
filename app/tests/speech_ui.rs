mod common;
use nana_ui_devtools::agent::RuntimeAgentSession;
use nanatype::i18n::Locale;
use nanatype::{
    app::speech::State,
    msg::{Msg, SpeechMsg},
    ui::{Ui, input, settings},
};
use nanatype_model::Document;
use nanatype_settings::{InputMode, Settings};
use nanatype_speech::controller::Phase;
use std::sync::Arc;

fn settle(session: &mut RuntimeAgentSession) {
    for _ in 0..4 {
        session.flush().unwrap();
    }
}
#[test]
fn speech_controls_fit_the_footer_and_interim_text_stays_out_of_the_draft() {
    for locale in [Locale::ZhCn, Locale::EnUs, Locale::JaJp] {
        for width in [720, 920, 1200] {
            for mode in [InputMode::Compose, InputMode::Mirror] {
                let mut settings = Settings::default();
                settings.general.input_mode = mode;
                let ui = Ui::new(Arc::new(settings), common::skin("nanatype.halo"), locale);
                ui.draft.set(Arc::new(Document::plain("confirmed")));
                ui.media.speech.set(Arc::new(State {
                    phase: Phase::Countdown,
                    remaining: 3,
                    partial: "尚未确认的文字 provisional text 未確定の文字".into(),
                    ..Default::default()
                }));
                let mut session =
                    common::session()
                        .themed(false)
                        .locale(locale)
                        .mount(width, 360, move || input::input_window(ui));
                settle(&mut session);
                let nodes = session.accessibility_dump();
                let send_label = match mode {
                    InputMode::Compose => ui.now_t("tb-send"),
                    InputMode::Mirror => ui.now_t("tb-send-mirror"),
                    _ => unreachable!(),
                };
                let send = nodes
                    .iter()
                    .find(|n| n.role == "button" && n.label.as_deref() == Some(&send_label))
                    .unwrap();
                assert!(
                    send.bounds.x >= 0.0 && send.bounds.x + send.bounds.width <= width as f32 + 1.0,
                    "{locale:?} {width}: {:?}",
                    send.bounds
                );
                let mic = nodes.iter().find(|n| {
                    n.role == "button"
                        && (n.label.as_deref() == Some(&ui.now_t("settings-speech"))
                            || n.label.as_deref() == Some(&ui.now_t("wb-voice")))
                });
                assert!(mic.is_some());
                assert_eq!(ui.draft.get_untracked().plain_text(), "confirmed");
                let send_id = send.id;
                assert!(session.click_node(send_id).unwrap());
                assert!(
                    session
                        .document_mut()
                        .context_mut()
                        .take_program_messages()
                        .into_iter()
                        .filter_map(|m| m.downcast::<Msg>().ok())
                        .any(|m| matches!(*m, Msg::Core(nanatype_core::Cmd::Send)))
                );
                if let Ok(out) = std::env::var("NANATYPE_SPEECH_CAPTURE")
                    && locale == Locale::ZhCn
                    && width == 720
                    && mode == InputMode::Compose
                {
                    std::fs::create_dir_all(&out).unwrap();
                    let (size, rgba) = session.screenshot_rgba().unwrap();
                    image::save_buffer(
                        std::path::Path::new(&out).join("input.png"),
                        &rgba,
                        size.width,
                        size.height,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
            }
        }
    }
}
#[test]
fn speech_settings_show_the_chosen_model_and_edit_takeover_recovery_in_all_locales() {
    for locale in [Locale::ZhCn, Locale::EnUs, Locale::JaJp] {
        let mut settings = Settings::default();
        settings.speech.preset = nanatype_settings::SpeechModelPreset::Qwen3AsrInt8;
        let ui = Ui::new(Arc::new(settings), common::skin("nanatype.halo"), locale);
        ui.settings_ui.page.set(settings::Page::AssetsVoice);
        ui.settings_ui.subtab.set(1);
        ui.settings_ui.advanced_open.set(true);
        ui.media.speech.set(Arc::new(State {
            phase: Phase::Paused,
            error: Some(nanatype_speech::Error::key("speech-model-invalid")),
            ..Default::default()
        }));
        let mut session =
            common::session()
                .themed(false)
                .locale(locale)
                .mount(1000, 900, move || settings::settings_window(ui));
        settle(&mut session);
        if let Some(out) = std::env::var_os("NANATYPE_SPEECH_CAPTURE_DIR") {
            std::fs::create_dir_all(&out).unwrap();
            session
                .screenshot_png(
                    std::path::PathBuf::from(out).join(format!("settings-{locale:?}.png")),
                )
                .unwrap();
        }
        let nodes = session.accessibility_dump();
        for key in [
            "speech-resume",
            "speech-stop",
            "speech-preset-download",
            "speech-preset-import",
        ] {
            assert!(
                nodes
                    .iter()
                    .any(|n| n.role == "button" && n.label.as_deref() == Some(&ui.now_t(key))),
                "{locale:?} {key}"
            );
        }
        let error = ui.now_t("speech-model-invalid");
        assert!(
            nodes
                .iter()
                .any(|n| n.label.as_deref() == Some(error.as_str())),
            "{locale:?} model error"
        );
    }

    // Verify the Web Speech API option renders its network warning clearly.
    let mut web_settings = Settings::default();
    web_settings.speech.backend = nanatype_settings::SpeechBackend::Web;
    let web_ui = Ui::new(
        Arc::new(web_settings),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    web_ui.settings_ui.page.set(settings::Page::AssetsVoice);
    web_ui.settings_ui.subtab.set(1);
    let mut web_session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(1000, 900, move || settings::settings_window(web_ui));
    settle(&mut web_session);
    let warn = web_ui.now_t("speech-web-network-warning");
    assert!(
        web_session
            .accessibility_dump()
            .iter()
            .any(|n| n.label.as_deref() == Some(warn.as_str()))
    );
}

#[test]
fn clicking_speech_toggle_and_stepping_through_phases_never_panics() {
    let ui = Ui::new(
        Arc::new(Settings::default()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    let mut input_session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(920, 360, move || input::input_window(ui));
    settle(&mut input_session);

    let mic_id = input_session
        .accessibility_dump()
        .iter()
        .find(|n| {
            n.role == "button"
                && (n.label.as_deref() == Some(&ui.now_t("settings-speech"))
                    || n.label.as_deref() == Some(&ui.now_t("wb-voice")))
        })
        .unwrap()
        .id;
    assert!(input_session.click_node(mic_id).unwrap());
    assert!(
        input_session
            .document_mut()
            .context_mut()
            .take_program_messages()
            .into_iter()
            .filter_map(|m| m.downcast::<Msg>().ok())
            .any(|m| matches!(*m, Msg::Speech(SpeechMsg::Toggle)))
    );

    let settings_ui = Ui::new(
        Arc::new(Settings::default()),
        common::skin("nanatype.halo"),
        Locale::ZhCn,
    );
    settings_ui
        .settings_ui
        .page
        .set(settings::Page::AssetsVoice);
    settings_ui.settings_ui.subtab.set(1);
    let mut settings_session =
        common::session()
            .themed(false)
            .locale(Locale::ZhCn)
            .mount(1000, 900, move || settings::settings_window(settings_ui));
    settle(&mut settings_session);

    let start_id = settings_session
        .accessibility_dump()
        .iter()
        .find(|n| n.role == "button" && n.label.as_deref() == Some(&ui.now_t("speech-start")))
        .unwrap()
        .id;
    assert!(settings_session.click_node(start_id).unwrap());
    assert!(
        settings_session
            .document_mut()
            .context_mut()
            .take_program_messages()
            .into_iter()
            .filter_map(|m| m.downcast::<Msg>().ok())
            .any(|m| matches!(*m, Msg::Speech(SpeechMsg::Toggle)))
    );

    for (phase, error) in [
        (Phase::Off, None),
        (Phase::Starting, None),
        (Phase::Listening, None),
        (Phase::Paused, None),
        (
            Phase::Error,
            Some(nanatype_speech::Error {
                key: "speech-device-error",
                detail: "simulated error".into(),
            }),
        ),
        (Phase::Off, None),
    ] {
        let next = Arc::new(State {
            phase,
            error,
            ..Default::default()
        });
        ui.media.speech.set(next.clone());
        settings_ui.media.speech.set(next);
        settle(&mut input_session);
        settle(&mut settings_session);
    }
}
