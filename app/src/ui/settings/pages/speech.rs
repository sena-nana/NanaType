use super::*;
use crate::msg::{SpeechMsg, TtsMsg};
use nana_ui::runtime::{ChipDismissed, TextInput, TextSubmitted};
use nanatype_settings::{SpeechBackend, SpeechDownloadSource, SpeechModelPreset};
use nanatype_tts::Voice;

const HOTWORDS_MAX_H: f32 = 160.0;

pub(super) fn settings(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
        section_with(
                ui,
                "",
                vec![
                    (
                        row(
                            ui,
                            "speech-input",
                            Some("speech-background-hint"),
                            listen_buttons(ui),
                        ),
                        None,
                    ),
                    shown_if(block(crate::ui::speech::status_text(ui)), move || {
                        crate::ui::speech::has_status(ui)
                    }),
                    (
                        row(
                            ui,
                            "speech-mode",
                            Some("speech-mode-hint"),
                            crate::ui::speech::mode(ui),
                        ),
                        None,
                    ),
                    (
                        row(
                            ui,
                            "speech-silence",
                            Some("speech-silence-hint"),
                            number_unit(
                                ui,
                                (1.0, 10.0),
                                "unit-seconds",
                                |s| f64::from(s.speech.silence_seconds),
                                |s, v| s.speech.silence_seconds = v.round() as u32,
                            ),
                        ),
                        None,
                    ),
                ],
            ),
            section_tools(
                ui,
                "speech-recognition",
                vec![tool(ui, ti::REFRESH, "speech-refresh", || {
                    Msg::Speech(SpeechMsg::Refresh)
                })],
                vec![
                    (
                        row(
                            ui,
                            "speech-backend",
                            Some("speech-backend-hint"),
                            select(
                                ui,
                                select_keys(
                                    ui,
                                    &[
                                        ("auto", "speech-backend-auto"),
                                        ("system", "speech-backend-system"),
                                        ("local", "speech-backend-local"),
                                        ("web", "speech-backend-web"),
                                    ],
                                ),
                                |s| {
                                    match s.speech.backend {
                                        SpeechBackend::Auto => "auto",
                                        SpeechBackend::System => "system",
                                        SpeechBackend::Local => "local",
                                        SpeechBackend::Web => "web",
                                    }
                                    .into()
                                },
                                |s, v| {
                                    s.speech.backend = match v {
                                        "system" => SpeechBackend::System,
                                        "local" => SpeechBackend::Local,
                                        "web" => SpeechBackend::Web,
                                        _ => SpeechBackend::Auto,
                                    };
                                    if s.speech.backend == SpeechBackend::System
                                        && s.speech.language.as_deref() == Some("auto")
                                    {
                                        s.speech.language = None;
                                    }
                                },
                            ),
                        ),
                        None,
                    ),
                    shown_if(web_notice_row(ui), move || {
                        ui.settings.with(|s| s.speech.backend == SpeechBackend::Web)
                    }),
                    shown_if(
                        row(
                            ui,
                            "speech-preset",
                            Some("speech-preset-hint"),
                            select(
                                ui,
                                select_keys(
                                    ui,
                                    &[
                                        ("sense_voice_int8", "speech-preset-sensevoice"),
                                        ("whisper_base_int8", "speech-preset-whisper"),
                                        ("qwen3_asr_int8", "speech-preset-qwen3"),
                                    ],
                                ),
                                |s| {
                                    match s.speech.preset {
                                        SpeechModelPreset::SenseVoiceInt8 => "sense_voice_int8",
                                        SpeechModelPreset::WhisperBaseInt8 => "whisper_base_int8",
                                        SpeechModelPreset::Qwen3AsrInt8 => "qwen3_asr_int8",
                                    }
                                    .into()
                                },
                                |s, v| {
                                    s.speech.preset = match v {
                                        "whisper_base_int8" => SpeechModelPreset::WhisperBaseInt8,
                                        "qwen3_asr_int8" => SpeechModelPreset::Qwen3AsrInt8,
                                        _ => SpeechModelPreset::SenseVoiceInt8,
                                    };
                                },
                            ),
                        ),
                        move || {
                            ui.settings.with(|s| {
                                matches!(
                                    s.speech.backend,
                                    SpeechBackend::Auto | SpeechBackend::Local
                                )
                            })
                        },
                    ),
                    shown_if(preset_manage_row(ui), move || {
                        ui.settings.with(|s| {
                            matches!(
                                s.speech.backend,
                                SpeechBackend::Auto | SpeechBackend::Local
                            )
                        })
                    }),
                    shown_if(
                        row(
                            ui,
                            "speech-download-source",
                            Some("speech-download-source-hint"),
                            select(
                                ui,
                                select_keys(
                                    ui,
                                    &[
                                        ("auto", "speech-download-source-auto"),
                                        ("china_mirror", "speech-download-source-china"),
                                        ("direct", "speech-download-source-direct"),
                                    ],
                                ),
                                |s| {
                                    match s.speech.download_source {
                                        SpeechDownloadSource::Auto => "auto",
                                        SpeechDownloadSource::ChinaMirror => "china_mirror",
                                        SpeechDownloadSource::Direct => "direct",
                                    }
                                    .into()
                                },
                                |s, v| {
                                    s.speech.download_source = match v {
                                        "china_mirror" => SpeechDownloadSource::ChinaMirror,
                                        "direct" => SpeechDownloadSource::Direct,
                                        _ => SpeechDownloadSource::Auto,
                                    };
                                },
                            ),
                        ),
                        move || {
                            ui.settings.with(|s| {
                                matches!(
                                    s.speech.backend,
                                    SpeechBackend::Auto | SpeechBackend::Local
                                )
                            })
                        },
                    ),
                    shown_if(
                        row_tip(
                            ui,
                            "speech-download-proxy",
                            "speech-download-proxy-hint",
                            code_text(
                                ui,
                                ui.now_t("speech-download-proxy-placeholder"),
                                field::MD,
                                |s| s.speech.download_proxy.clone(),
                                |s, v| s.speech.download_proxy = v,
                            ),
                        ),
                        move || {
                            ui.settings.with(|s| {
                                matches!(
                                    s.speech.backend,
                                    SpeechBackend::Auto | SpeechBackend::Local
                                )
                            })
                        },
                    ),
                    (footprint_row(ui), None),
                    shown_if(
                        row(
                            ui,
                            "speech-device",
                            None,
                            live_select(
                                ui,
                                move || {
                                    let chosen = ui.settings.with(|s| s.speech.device.clone());
                                    let mut options =
                                        vec![(String::new(), ui.now_t("speech-device-default"))];
                                    let devices = ui.speech.with(|s| s.inventory.devices.clone());
                                    options.extend(
                                        devices.iter().map(|n| (n.clone(), n.clone())),
                                    );
                                    if let Some(saved) = chosen
                                        && !saved.is_empty()
                                        && !devices.iter().any(|n| n == &saved)
                                    {
                                        options.push((saved.clone(), saved));
                                    }
                                    options
                                },
                                |s| s.speech.device.clone().unwrap_or_default(),
                                |s, v| s.speech.device = (!v.is_empty()).then(|| v.into()),
                            ),
                        ),
                        move || ui.settings.with(|s| s.speech.backend != SpeechBackend::Web),
                    ),
                    (
                        row(
                            ui,
                            "speech-language",
                            Some("speech-language-hint"),
                            live_select(
                                ui,
                                move || {
                                    let (backend, preset) =
                                        ui.settings.with(|s| (s.speech.backend, s.speech.preset));
                                    let mut options =
                                        vec![(String::new(), ui.now_t("speech-language-default"))];
                                    options.extend(
                                        [
                                            ("zh-CN", "中文"),
                                            ("en-US", "English"),
                                            ("ja-JP", "日本語"),
                                        ]
                                        .map(|(v, l)| (v.to_string(), l.to_string())),
                                    );
                                    if backend != SpeechBackend::System {
                                        options.push((
                                            "auto".into(),
                                            ui.now_t("speech-language-auto"),
                                        ));
                                        for (code, label) in
                                            nanatype_speech::local_languages_for(preset)
                                        {
                                            if !options.iter().any(|(v, _)| *v == code) {
                                                options.push((code, label));
                                            }
                                        }
                                    }
                                    if backend != SpeechBackend::Local {
                                        let languages = ui
                                            .speech
                                            .with(|s| s.inventory.system_languages.clone());
                                        for tag in languages {
                                            if !options.iter().any(|(v, _)| *v == tag) {
                                                options.push((tag.clone(), tag));
                                            }
                                        }
                                    }
                                    options
                                },
                                |s| s.speech.language.clone().unwrap_or_default(),
                                |s, v| s.speech.language = (!v.is_empty()).then(|| v.into()),
                            ),
                        ),
                        None,
                    ),
                ],
            ),
            style_section(ui),
            tts(ui),
    ))
}

fn web_notice_row(ui: Ui) -> Row {
    block(dynamic(
        move || {
            (
                ui.locale.get(),
                ui.speech.with(|s| s.web_bridge_url.clone()),
            )
        },
        move |(_, url)| {
            let mut items: Vec<AnyView> = vec![hint(ui.now_t("speech-web-network-warning"))];
            if url.is_some() {
                items.push(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .wrap(true)
                            .align(AlignSpec::Center),
                    )
                    .children(button(ui, "speech-web-open", || {
                        Msg::Speech(SpeechMsg::OpenWebBridge)
                    }))
                    .into_any(),
                );
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(items)
            .into_any()
        },
    ))
}

fn footprint_row(ui: Ui) -> Row {
    block(dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| (s.speech.backend, s.speech.preset)),
            )
        },
        move |(_, (backend, preset))| {
            let detail = match backend {
                SpeechBackend::Web => ui.now_t("speech-footprint-web"),
                SpeechBackend::System => ui.now_t("speech-footprint-system"),
                SpeechBackend::Auto | SpeechBackend::Local => {
                    let est = nanatype_speech::perf::estimate_footprint(*preset);
                    ui.tr(
                        "speech-footprint-local",
                        &[
                            ("disk", u64::from(est.disk_mb).into()),
                            ("ram_min", u64::from(est.ram_mb_min).into()),
                            ("ram_max", u64::from(est.ram_mb_max).into()),
                            ("threads", (est.threads as u64).into()),
                        ],
                    )
                }
            };
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((Type::Label.view(ui.now_t("speech-footprint")), hint(detail)))
            .into_any()
        },
    ))
}

fn preset_manage_row(ui: Ui) -> Row {
    block(dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| s.speech.preset),
                ui.speech.with(|s| (s.downloading.clone(), s.preset_ready)),
            )
        },
        move |(_, preset, (downloading, _))| {
            let preset = *preset;
            let ready = ui.speech.with_untracked(|s| s.preset_is_ready(preset));
            let is_downloading = downloading.is_some();
            let status_text = if let Some(dl) = downloading.as_ref() {
                crate::app::speech::format_download_progress(ui, dl)
            } else if ready {
                ui.now_t("speech-preset-status-ready")
            } else {
                ui.now_t("speech-preset-status-missing")
            };

            let import_btn = button(ui, "speech-preset-import", || {
                Msg::PickFile(crate::msg::FileTarget::SpeechModelArchive)
            });
            let actions: Vec<AnyView> = if is_downloading {
                vec![button(ui, "speech-download-cancel", || {
                    Msg::Speech(SpeechMsg::CancelDownload)
                })]
            } else if ready {
                vec![
                    import_btn,
                    icon_action(ui, "speech-preset-delete", ti::TRASH, move || {
                        Msg::Speech(SpeechMsg::DeletePreset(preset))
                    }),
                ]
            } else {
                vec![
                    widget(
                        Button::new(ui.now_t("speech-preset-download"))
                            .icon(ti::DOWNLOAD)
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Small),
                    )
                    .key("speech-preset-download-btn")
                    .on_cx(move |_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Speech(SpeechMsg::DownloadPreset(preset)));
                    })
                    .into_any(),
                    import_btn,
                ]
            };

            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                hint(status_text),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children(actions),
            ))
            .into_any()
        },
    ))
}

fn style_section(ui: Ui) -> AnyView {
    let enabled = |s: &Settings| s.speech.style.enabled;
    section_with(
        ui,
        "speech-style",
        vec![
            (
                Row::inset(toggle_row!(
                    ui,
                    "speech-style-enabled",
                    speech.style.enabled
                )),
                None,
            ),
            when_on(
                ui,
                enabled,
                vec![
                    toggle_row!(
                        ui,
                        "speech-style-learn-edits",
                        speech.style.learn_from_edits
                    ),
                    toggle_row!(ui, "speech-style-learn-text", speech.style.learn_from_text),
                    row(
                        ui,
                        "speech-style-vocab-limit",
                        Some("speech-style-vocab-limit-hint"),
                        number_unit(
                            ui,
                            (20.0, 500.0),
                            "speech-style-vocab-unit",
                            |s| s.speech.style.max_vocab_size as f64,
                            |s, v| s.speech.style.max_vocab_size = v.round() as usize,
                        ),
                    ),
                    toggle_row!(ui, "speech-style-clean-fillers", speech.style.clean_fillers),
                    row(
                        ui,
                        "speech-style-period",
                        Some("speech-style-period-hint"),
                        segmented(
                            ui,
                            select_keys(
                                ui,
                                &[
                                    ("auto", "speech-style-period-auto"),
                                    ("strip", "speech-style-period-strip"),
                                    ("keep", "speech-style-period-keep"),
                                ],
                            ),
                            |s| match s.speech.style.strip_trailing_period {
                                None => "auto".into(),
                                Some(true) => "strip".into(),
                                Some(false) => "keep".into(),
                            },
                            |s, v| {
                                s.speech.style.strip_trailing_period = match v {
                                    "strip" => Some(true),
                                    "keep" => Some(false),
                                    _ => None,
                                };
                            },
                        ),
                    ),
                    row(
                        ui,
                        "speech-style-hotwords",
                        Some("speech-style-hotwords-hint"),
                        hotword_add_field(ui),
                    ),
                ],
            ),
            shown_if(hotword_chips(ui), move || {
                ui.settings
                    .with(|s| enabled(s) && !s.speech.style.custom_hotwords.is_empty())
            }),
            when_on(ui, enabled, vec![style_summary_row(ui)]),
        ],
    )
}

fn split_hotwords(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', ',', '，', '、'])
        .map(str::trim)
        .filter(|w| !w.is_empty())
}

fn hotword_add_field(ui: Ui) -> AnyView {
    let draft = signal(String::new());
    let add = move || {
        let text = draft.get_untracked();
        draft.set(String::new());
        edit(move |s| {
            for word in split_hotwords(&text) {
                let w: String = word.chars().take(64).collect();
                if !w.is_empty() && !s.speech.style.custom_hotwords.contains(&w) {
                    s.speech.style.custom_hotwords.push(w);
                }
            }
            if s.speech.style.custom_hotwords.len() > nanatype_settings::MAX_SPEECH_HOTWORDS {
                s.speech
                    .style
                    .custom_hotwords
                    .truncate(nanatype_settings::MAX_SPEECH_HOTWORDS);
            }
        })
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .align(AlignSpec::Center),
    )
    .children((
        widget(Stack::row(0.0).width(LengthSpec::Px(field::MD))).children(
            widget(
                crate::ui::kit::text_input("")
                    .placeholder(ui.now_t("speech-style-hotwords-placeholder"))
                    .size(ControlSize::Small),
            )
            .bind(move |input: &mut TextInput| {
                let text = draft.get();
                if input.state.value.as_ref() != text.as_str() {
                    input.state.replace_value(text);
                }
            })
            .on(move |e: &TextChanged| draft.set(e.value.chars().take(1024).collect()))
            .on_cx(move |_, _: &TextSubmitted, cx| cx.dispatch_program_all(add())),
        ),
        button(ui, "text-match-add-button", add),
    ))
    .into_any()
}

fn hotword_chips(ui: Ui) -> Row {
    block(dynamic(
        move || ui.settings.with(|s| s.speech.style.custom_hotwords.clone()),
        move |list| {
            if list.is_empty() {
                return widget(Stack::row(0.0)).into_any();
            }
            let remove = ui.now_t("text-match-remove");
            let chips: Vec<AnyView> = list
                .iter()
                .map(|word| {
                    let gone = word.clone();
                    widget(
                        Chip::new(word.as_str())
                            .dismissible(true)
                            .close_label(remove.clone())
                            .size(ControlSize::Small),
                    )
                    .on_cx(move |_, _: &ChipDismissed, cx| {
                        let gone = gone.clone();
                        cx.dispatch_program_all(edit(move |s| {
                            s.speech.style.custom_hotwords.retain(|w| *w != gone);
                        }))
                    })
                    .into_any()
                })
                .collect();
            widget(
                nana_ui::runtime::ScrollView::new(nana_ui::runtime::ScrollAxes::Vertical)
                    .with_layout(|l| {
                        l.width = Some(LengthSpec::Fill);
                        l.max_height = Some(LengthSpec::Px(HOTWORDS_MAX_H));
                        l.min_height = Some(LengthSpec::Px(0.0));
                    }),
            )
            .children(
                widget(Stack::row(0.0).gap_step(gap::step::TIGHT).wrap(true)).children(chips),
            )
            .into_any()
        },
    ))
}

fn style_summary_row(ui: Ui) -> Row {
    block(dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| s.speech.style.max_vocab_size),
                ui.speech.with(|s| (s.learned_count, s.vocab_count)),
            )
        },
        move |(_, limit, (learned, vocab))| {
            let summary = ui.tr(
                "speech-style-learned-summary",
                &[
                    ("rules", (*learned as u64).into()),
                    ("vocab", (*vocab as u64).into()),
                    ("limit", (*limit as u64).into()),
                ],
            );
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                hint(summary),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children((
                    button(ui, "speech-style-refresh", || {
                        Msg::Speech(SpeechMsg::RefreshStyleFromHistory)
                    }),
                    button(ui, "speech-style-clear", || {
                        Msg::Speech(SpeechMsg::ClearLearnedStyle)
                    }),
                )),
            ))
            .into_any()
        },
    ))
}

/// Reading sent lines aloud: the switch, then the voices (a default one and
/// each character's), pace and loudness, and what else is read.
fn tts(ui: Ui) -> AnyView {
    // Only the interface language's voices at first; fall back to all if none match.
    let preferred = primary(ui.locale.get_untracked().tag()).to_owned();
    let initial = ui.tts_voices.with_untracked(|voices| {
        if voices.is_empty() || voices.iter().any(|v| primary(&v.language) == preferred) {
            preferred
        } else {
            String::new()
        }
    });
    let filter = signal(initial);
    let mut top_rows = vec![
        row(ui, "tts-language", None, language_filter(ui, filter)),
        row(
            ui,
            "tts-voice",
            Some("tts-voice-hint"),
            live_select(
                ui,
                move || voice_options(ui, filter, "tts-voice-system", |s| s.tts.voice.clone()),
                |s| s.tts.voice.clone().unwrap_or_default(),
                |s, v| s.tts.voice = (!v.is_empty()).then(|| v.into()),
            ),
        ),
    ];
    if !nanatype_tts::Tts::available() {
        top_rows.insert(0, block(hint(ui.now_t("tts-unavailable"))));
    }
    let characters_row = Row::inset(dynamic(
        move || {
            ui.settings.with(|s| {
                s.general
                    .characters
                    .iter()
                    .map(|c| c.name.clone())
                    .collect::<Vec<_>>()
            })
        },
        move |names| {
            let rows: Vec<Row> = names
                .iter()
                .enumerate()
                .map(|(i, name)| character_voice(ui, filter, i, name))
                .collect();
            Row::inset(widget(Stack::column(0.0)).children(divided(rows)))
        },
    ));
    let bottom_rows = vec![
        row(
            ui,
            "tts-rate",
            None,
            slider(
                ui,
                (0.5, 2.0, 0.05),
                "×",
                |s| f64::from(s.tts.rate),
                |s, v| s.tts.rate = v as f32,
            ),
        ),
        row(
            ui,
            "tts-volume",
            None,
            percent(
                ui,
                |s| f64::from(s.tts.volume),
                |s, v| s.tts.volume = v as f32,
            ),
        ),
        toggle_row!(ui, "tts-chat", tts.chat),
        toggle_row!(ui, "tts-pace", tts.pace_typing),
    ];
    let enabled = |s: &Settings| s.tts.enabled;
    section_tools(
        ui,
        "tts",
        vec![
            info_tip(ui, "tts-hint"),
            tool(ui, ti::REFRESH, "tts-refresh", || Msg::Tts(TtsMsg::Refresh)),
            widget(Stack::row(0.0))
                .visible(move || {
                    nanatype_tts::Tts::available() && ui.settings.with(|s| enabled(s))
                })
                .children(tool(ui, ti::PLAYER_PLAY, "tts-test", || {
                    Msg::Tts(TtsMsg::Test(None))
                }))
                .into_any(),
        ],
        vec![
            (toggle_row!(ui, "tts-enabled", tts.enabled), None),
            when_on(ui, enabled, top_rows),
            shown_if(characters_row, move || {
                ui.settings
                    .with(|s| enabled(s) && !s.general.characters.is_empty())
            }),
            when_on(ui, enabled, bottom_rows),
        ],
    )
}

/// `ja` of `ja-JP`.
fn primary(tag: &str) -> &str {
    tag.split(['-', '_']).next().unwrap_or(tag)
}

/// Which languages' voices the pickers list: one, or all of them.
fn language_filter(ui: Ui, filter: Signal<String>) -> AnyView {
    let build = move || -> Vec<SelectOption> {
        let mut languages: Vec<String> = ui
            .tts_voices
            .with(|v| v.iter().map(|v| primary(&v.language).to_owned()).collect());
        languages.sort();
        languages.dedup();
        std::iter::once(SelectOption::new("", ui.now_t("tts-language-all")))
            .chain(
                languages
                    .into_iter()
                    .map(|l| SelectOption::new(l.clone(), l)),
            )
            .collect()
    };
    widget(Stack::row(0.0).width(LengthSpec::Px(field::MD)))
        .children(
            widget(
                Select::new(Some(filter.get_untracked()))
                    .options(build())
                    .size(ControlSize::Small),
            )
            .bind(move |s: &mut Select| {
                let opts = build();
                if s.options.len() != opts.len()
                    || s.options.iter().zip(&opts).any(|(a, b)| a.value != b.value)
                {
                    s.options = opts;
                }
                let v: Arc<str> = filter.get().into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on(move |e: &SelectChanged| filter.set(e.value.to_string())),
        )
        .into_any()
}

/// The voices of the filtered language, by language and name, after the
/// default; the chosen one stays listed under another filter.
fn voice_options(
    ui: Ui,
    filter: Signal<String>,
    default_key: &str,
    chosen: impl Fn(&Settings) -> Option<String>,
) -> Vec<(String, String)> {
    let filter = filter.get();
    let chosen = ui.settings.with(|s| chosen(s));
    let label = |v: &Voice| format!("{} · {}", v.name, v.language);
    let mut options = vec![(String::new(), ui.now_t(default_key))];
    ui.tts_voices.with(|voices| {
        options.extend(
            voices
                .iter()
                .filter(|v| {
                    filter.is_empty()
                        || primary(&v.language) == filter
                        || chosen.as_deref() == Some(v.id.as_str())
                })
                .map(|v| (v.id.clone(), label(v))),
        );
        // A voice no longer installed still shows what is set.
        if let Some(id) = chosen
            && !voices.iter().any(|v| v.id == id)
        {
            options.push((id.clone(), id));
        }
    });
    options
}

/// Character `i`'s voice, with a sample of it.
fn character_voice(ui: Ui, filter: Signal<String>, i: usize, name: &str) -> Row {
    let label = if name.is_empty() {
        ui.tr("general-character-unnamed", &[("n", (i as u64 + 1).into())])
    } else {
        ui.tr("tts-character-voice", &[("name", name.to_owned().into())])
    };
    row_text(
        label,
        None,
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .wrap(true)
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            live_select(
                ui,
                move || {
                    voice_options(ui, filter, "tts-voice-default", move |s| {
                        s.general.characters.get(i).and_then(|c| c.voice.clone())
                    })
                },
                move |s| {
                    s.general
                        .characters
                        .get(i)
                        .and_then(|c| c.voice.clone())
                        .unwrap_or_default()
                },
                move |s, v| {
                    if let Some(c) = s.general.characters.get_mut(i) {
                        c.voice = (!v.is_empty()).then(|| v.into());
                    }
                },
            ),
            widget(
                Button::new(ui.now_t("tts-test"))
                    .size(ControlSize::Small)
                    .kind(nana_ui::ButtonKind::Subtle),
            )
            .bind(|b: &mut Button| b.disabled = !nanatype_tts::Tts::available())
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Tts(TtsMsg::Test(Some(i))));
            }),
        ))
        .into_any(),
    )
}

/// Start or stop listening, and Resume while it is paused: bound in place,
/// so the row's control slot keeps its size as the phase changes.
fn listen_buttons(ui: Ui) -> AnyView {
    use nanatype_speech::controller::Phase;
    let phase = move || ui.speech.with(|s| s.phase);
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .wrap(true)
            .align(AlignSpec::Center),
    )
    .children((
        widget(
            Button::new(ui.now_t("speech-start"))
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small),
        )
        .key("speech-listen-toggle-btn")
        .bind(move |b: &mut Button| {
            let active = phase().active();
            let key = if active {
                "speech-stop"
            } else {
                "speech-start"
            };
            let label = super::I18N.t_in(ui.locale.get(), key);
            if b.label != label {
                b.label = label;
            }
            let kind = if active {
                ButtonKind::Subtle
            } else {
                ButtonKind::Primary
            };
            if b.kind != kind {
                b.kind = kind;
            }
        })
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Speech(SpeechMsg::Toggle))),
        widget(Stack::row(0.0))
            .visible(move || {
                let p = phase();
                p.active() && matches!(p, Phase::Paused | Phase::Error)
            })
            .children(button(ui, "speech-resume", || {
                Msg::Speech(SpeechMsg::Resume)
            })),
    ))
    .into_any()
}
