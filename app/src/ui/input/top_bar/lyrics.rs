use std::sync::Arc;

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, signal, widget};
use nana_ui::runtime::{
    Activate, FocusWithinChanged, IconButton, NumberChanged, NumberInput, Select, SelectChanged,
    SelectOption, Stack, StatusBadge, Text,
};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, RadiusTier, SemanticColorRole, StatusTone};
use nanatype_lyrics::{FetchStatus, LyricSource, PlaybackState};
use nanatype_settings::Lock;

use super::{Ui, overlay_card_shell};
use crate::app::lyrics::UiState;
use crate::msg::{FileTarget, LyricsMsg, Msg, SettingsMsg, WindowMsg};
use crate::ui::kit::{self, Tone, Type, gap, inset};
use crate::ui::settings::{SettingsRoute, StreamExtendTab};
use crate::ui::{I18N, InputPopupPanel};

pub(in crate::ui::input) fn lyrics_tone(ui: Ui) -> Tone {
    ui.media.lyrics.with(|st| {
        if !st.enabled {
            Tone::Neutral
        } else if matches!(st.fetch_status, FetchStatus::Error(_)) {
            Tone::Danger
        } else if st.status == PlaybackState::Playing {
            Tone::Success
        } else if st.status == PlaybackState::Paused || st.fetch_status == FetchStatus::Searching {
            Tone::Warning
        } else {
            Tone::Neutral
        }
    })
}

fn source_label(locale: crate::i18n::Locale, source: &LyricSource) -> String {
    let key = match source {
        LyricSource::ManualFile => "lyrics-source-manual",
        LyricSource::LocalFolder => "lyrics-source-local",
        LyricSource::Lrclib => "lyrics-source-lrclib",
        LyricSource::Netease => "lyrics-source-netease",
        LyricSource::QqMusic => "lyrics-source-qq-music",
    };
    I18N.t_in(locale, key)
}

fn status_badge_info(locale: crate::i18n::Locale, st: &UiState) -> (String, StatusTone) {
    if !st.enabled {
        return (I18N.t_in(locale, "lyrics-status-off"), StatusTone::Neutral);
    }
    if !st.platform_supported {
        return (
            I18N.t_in(locale, "lyrics-status-unsupported"),
            StatusTone::Warning,
        );
    }
    match (&st.status, &st.fetch_status) {
        (_, FetchStatus::Searching) => (
            I18N.t_in(locale, "lyrics-status-searching"),
            Tone::Accent.status(),
        ),
        (_, FetchStatus::Error(_)) => {
            (I18N.t_in(locale, "lyrics-status-error"), StatusTone::Danger)
        }
        (PlaybackState::Playing, FetchStatus::NotFound) => (
            I18N.t_in(locale, "lyrics-status-not-found"),
            StatusTone::Warning,
        ),
        (PlaybackState::Playing, _) => (
            I18N.t_in(locale, "lyrics-status-playing"),
            StatusTone::Success,
        ),
        (PlaybackState::Paused, _) => (
            I18N.t_in(locale, "lyrics-status-paused"),
            StatusTone::Warning,
        ),
        (PlaybackState::Stopped, _) => {
            (I18N.t_in(locale, "lyrics-status-idle"), StatusTone::Neutral)
        }
    }
}

fn format_candidate_label(
    locale: crate::i18n::Locale,
    c: &crate::app::lyrics::LyricsCandidateUi,
) -> String {
    let src = source_label(locale, &c.source);
    let mut tags = Vec::new();
    if c.has_word_sync {
        tags.push(I18N.t_in(locale, "lyrics-tag-word-sync"));
    } else if !c.has_synced {
        tags.push(I18N.t_in(locale, "lyrics-tag-plain"));
    }
    if c.has_translation {
        tags.push(I18N.t_in(locale, "lyrics-tag-translation"));
    }
    let meta = if c.artist.is_empty() {
        c.title.clone()
    } else if c.title.is_empty() {
        c.artist.clone()
    } else {
        format!("{} - {}", c.title, c.artist)
    };
    if tags.is_empty() {
        format!("[{src}] {meta}")
    } else {
        format!("[{src}] {meta} ({})", tags.join(" · "))
    }
}

/// Steppers and arrow keys move the timing offset by this much; typed values
/// keep any whole millisecond.
const OFFSET_STEP_MS: f64 = 100.0;

/// The current track's timing offset as a number field in milliseconds.
fn offset_input(ui: Ui) -> AnyView {
    let max = f64::from(nanatype_lyrics::MAX_USER_OFFSET_MS);
    let focused = signal(false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(kit::field::SM))
            .with_layout(crate::ui::tnum),
    )
    .children(
        widget({
            let initial = ui.media.lyrics.with_untracked(|st| st.user_offset_ms);
            let mut n = kit::number_input_continuous(f64::from(initial))
                .range(-max, max)
                .step(OFFSET_STEP_MS)
                .unit("ms")
                .size(ControlSize::Small);
            crate::ui::tnum(Arc::make_mut(&mut n.style.layout));
            n
        })
        .key("input-lyrics-offset-input")
        .on(move |e: &FocusWithinChanged| {
            focused.set_if_changed(e.focused);
        })
        .bind(move |n: &mut NumberInput| {
            let want = ui.media.lyrics.with(|st| st.user_offset_ms);
            if !focused.get() {
                n.assign(f64::from(want));
            }
        })
        .on_cx(|_, e: &NumberChanged, cx| {
            // The field is clamped to ±MAX_USER_OFFSET_MS, so the cast holds.
            #[allow(clippy::cast_possible_truncation)]
            let ms = e.value.round() as i32;
            cx.dispatch_program_all(Msg::Lyrics(LyricsMsg::SetOffset(ms)));
        }),
    )
    .into_any()
}

pub(in crate::ui::input) fn lyrics_card(ui: Ui) -> AnyView {
    let toggles_card =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(kit::rows(vec![
            kit::switch_row(
                ui.now_t("lyrics-enabled"),
                "input-lyrics-enabled-toggle",
                move || ui.chrome.settings.with(|s| s.lyrics.enabled),
                |_| Msg::Lyrics(LyricsMsg::ToggleEnabled),
            ),
            kit::switch_row(
                ui.now_t("window-lyrics"),
                "input-lyrics-window-toggle",
                move || ui.chrome.settings.with(|s| s.overlays.lyrics.visible),
                |v| {
                    Msg::Settings(SettingsMsg::SetOverlayVisible {
                        target: crate::windows::OverlayId::Lyrics,
                        visible: v,
                    })
                },
            ),
            kit::switch_row(
                ui.now_t(if cfg!(target_os = "macos") {
                    "output-syphon"
                } else {
                    "output-spout"
                }),
                "input-lyrics-spout-toggle",
                move || ui.chrome.settings.with(|s| s.output.lyrics.enabled),
                |v| {
                    Msg::Settings(SettingsMsg::SetOutputEnabled {
                        target: crate::windows::OverlayId::Lyrics,
                        enabled: v,
                    })
                },
            ),
            kit::switch_row(
                ui.now_t("overlay-menu-lock"),
                "input-lyrics-lock-toggle",
                move || {
                    ui.chrome
                        .settings
                        .with(|s| s.overlays.lyrics.lock == Lock::Locked)
                },
                |v| {
                    Msg::Settings(SettingsMsg::SetOverlayLock {
                        target: crate::windows::OverlayId::Lyrics,
                        lock: if v { Lock::Locked } else { Lock::Interactive },
                    })
                },
            ),
        ]));

    let unsupported_banner = widget(Stack::column(0.0).width(LengthSpec::Fill))
        .visible(move || ui.media.lyrics.with(|st| !st.platform_supported))
        .children(kit::callout(
            Tone::Warning,
            ui.now_t("lyrics-platform-unsupported"),
        ));

    let now_playing_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill))
        .children(
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        Text::new(ui.now_t("lyrics-no-track"))
                            .style({
                                let mut st = Type::Strong.style();
                                let l = Arc::make_mut(&mut st.layout);
                                l.min_width = Some(LengthSpec::Px(0.0));
                                l.flex_grow = Some(1.0);
                                l.flex_shrink = Some(1.0);
                                st
                            })
                            .truncating(),
                    )
                    .bind(move |t: &mut Text| {
                        let locale = ui.chrome.locale.get();
                        let label = ui.media.lyrics.with(|st| {
                            if st.track_label.is_empty() {
                                I18N.t_in(locale, "lyrics-no-track")
                            } else {
                                st.track_label.clone()
                            }
                        });
                        if t.value != label {
                            t.value = label;
                        }
                    }),
                    widget(StatusBadge::new(String::new(), StatusTone::Neutral).compact(true))
                        .bind(move |b: &mut StatusBadge| {
                            let locale = ui.chrome.locale.get();
                            let (label, tone) =
                                ui.media.lyrics.with(|st| status_badge_info(locale, st));
                            let label: Arc<str> = label.into();
                            if b.label != label {
                                b.label = label;
                            }
                            b.tone = tone;
                        }),
                )),
                widget(
                    Text::new(String::new())
                        .style(Type::Small.style())
                        .color(SemanticColorRole::Muted)
                        .truncating(),
                )
                .visible(move || {
                    ui.media.lyrics.with(|st| {
                        st.app_name.is_some()
                            || st.selected_source.is_some()
                            || matches!(st.fetch_status, FetchStatus::Error(_))
                    })
                })
                .bind(move |t: &mut Text| {
                    let locale = ui.chrome.locale.get();
                    let next = ui.media.lyrics.with(|st| {
                        if let FetchStatus::Error(err) = &st.fetch_status {
                            return err.clone();
                        }
                        let mut parts = Vec::new();
                        if let Some(app) = &st.app_name {
                            parts.push(app.clone());
                        }
                        if let Some(src) = &st.selected_source {
                            parts.push(source_label(locale, src));
                        }
                        parts.join(" · ")
                    });
                    if t.value != next {
                        t.value = next;
                    }
                }),
                widget(
                    Text::new(String::new())
                        .style(Type::Body.style())
                        .truncating(),
                )
                .visible(move || ui.media.lyrics.with(|st| !st.active_line.is_empty()))
                .bind(move |t: &mut Text| {
                    let line = ui.media.lyrics.with(|st| st.active_line.clone());
                    if t.value != line {
                        t.value = line;
                    }
                }),
            )),
        );

    let cached_players = signal(Vec::<(String, String)>::new());
    let player_select = widget(
        Select::new(Some(String::new()))
            .options(vec![SelectOption::new("", ui.now_t("lyrics-player-auto"))])
            .size(ControlSize::Small),
    )
    .key("input-lyrics-player-select")
    .bind(move |s: &mut Select| {
        let auto = I18N.t_in(ui.chrome.locale.get(), "lyrics-player-auto");
        let pinned = ui.chrome.settings.with(|cfg| cfg.lyrics.pinned_app.clone());
        let opts = ui
            .media
            .lyrics
            .with(|st| crate::app::lyrics::player_options(st, pinned.as_deref(), auto, true));
        if cached_players.with_untracked(|prev| prev.as_slice() != opts.as_slice()) {
            cached_players.set(opts.clone());
            s.options = opts
                .into_iter()
                .map(|(v, l)| SelectOption::new(v, l))
                .collect();
        }
        let val: Arc<str> = pinned.unwrap_or_default().into();
        if s.value.as_ref() != Some(&val) {
            s.value = Some(val);
        }
    })
    .on_cx(|_, e: &SelectChanged, cx| {
        let val = e.value.trim().to_owned();
        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetLyricsPinnedApp(
            (!val.is_empty()).then_some(val),
        )));
    });

    let player_row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Label.view(ui.now_t("lyrics-player-label")),
        kit::spacer(),
        widget(Stack::row(0.0).width(LengthSpec::Px(kit::field::MD))).children(player_select),
    ));

    // 标签、偏移数字框和重置按钮同一行，与播放器来源行对齐。
    let offset_row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Label.view(ui.now_t("lyrics-offset-label")),
        kit::spacer(),
        offset_input(ui),
        widget(
            IconButton::new(ti::ARROW_BACK_UP, ui.now_t("lyrics-offset-reset"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("lyrics-offset-reset")),
        )
        .key("input-lyrics-offset-reset")
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Lyrics(LyricsMsg::ResetOffset));
        }),
    ));

    let sync_card =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(kit::rows(vec![
            player_row.into_any(),
            offset_row.into_any(),
        ]));

    let cached_cands = signal(Vec::<(String, String)>::new());
    let candidate_select = widget(
        Select::new(None::<String>)
            .options(Vec::new())
            .size(ControlSize::Small),
    )
    .key("input-lyrics-candidate-select")
    .bind(move |s: &mut Select| {
        let locale = ui.chrome.locale.get();
        let (opts, selected_val) = ui.media.lyrics.with(|st| {
            let opts: Vec<(String, String)> = st
                .candidates
                .iter()
                .map(|c| (c.index.to_string(), format_candidate_label(locale, c)))
                .collect();
            let sel = st
                .candidates
                .iter()
                .find(|c| c.selected)
                .map(|c| c.index.to_string());
            (opts, sel)
        });
        if cached_cands.with_untracked(|prev| prev.as_slice() != opts.as_slice()) {
            cached_cands.set(opts.clone());
            s.options = opts
                .into_iter()
                .map(|(v, l)| SelectOption::new(v, l))
                .collect();
        }
        let val: Option<Arc<str>> = selected_val.map(Into::into);
        if s.value != val {
            s.value = val;
        }
    })
    .on_cx(|_, e: &SelectChanged, cx| {
        if let Ok(idx) = e.value.parse::<usize>() {
            cx.dispatch_program_all(Msg::Lyrics(LyricsMsg::SelectCandidate(idx)));
        }
    });

    // 候选下拉占满剩余宽度，操作收成同一行的图标按钮（文字放进提示）。
    let action_button =
        |icon: nana_ui_core::Icon, label: String, key: &'static str, msg: fn() -> Msg| {
            widget(
                IconButton::new(icon, label.clone())
                    .size(ControlSize::Small)
                    .with_tooltip(label),
            )
            .key(key)
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(msg());
            })
        };

    let source_card = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(kit::grow_column(0.0)).children((
                widget(
                    Text::new(ui.now_t("lyrics-no-candidates"))
                        .style(Type::Small.style())
                        .color(SemanticColorRole::Muted)
                        .truncating(),
                )
                .visible(move || ui.media.lyrics.with(|st| st.candidates.is_empty())),
                widget(Stack::row(0.0).width(LengthSpec::Fill))
                    .visible(move || ui.media.lyrics.with(|st| !st.candidates.is_empty()))
                    .children(candidate_select),
            )),
            action_button(
                ti::REFRESH,
                ui.now_t("lyrics-refresh-search"),
                "input-lyrics-refresh",
                || Msg::Lyrics(LyricsMsg::RefreshSearch),
            ),
            action_button(
                ti::FILE_MUSIC,
                ui.now_t("lyrics-import-lrc"),
                "input-lyrics-import-lrc",
                || Msg::PickFile(FileTarget::LyricsFile),
            ),
            action_button(
                ti::X,
                ui.now_t("lyrics-clear-manual"),
                "input-lyrics-clear-manual",
                || Msg::Lyrics(LyricsMsg::ClearManualFile),
            )
            .visible(move || ui.media.lyrics.with(|st| st.manual_lrc_path.is_some())),
        )),
    );

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((
        super::overlay_card_header(
            None,
            kit::settings_link_button(ui.now_t("lyrics-open-settings"), |cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                    route: SettingsRoute::StreamExtend(StreamExtendTab::Lyrics),
                    advanced: false,
                }));
            })
            .key("input-lyrics-open-settings"),
        ),
        unsupported_banner,
        toggles_card,
        now_playing_card,
        sync_card,
        source_card,
    ))
    .into_any();

    overlay_card_shell("input-overlay-lyrics", body)
}
