use nana_ui::runtime::FocusWithinChanged;
use nana_ui_core::RadiusTier;

use crate::msg::{HostMsg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{Tone, Type, gap, inset};
use crate::windows::{AppWindow, OverlayId};

use super::toolbar::toolbar;
use super::*;

/// The quoted viewer's avatar on the reply bar.
const REPLY_AVATAR: f32 = 20.0;
/// Minimum height of the upper live chat pane.
const MIN_CHAT_PANE_H: f32 = 120.0;
/// Minimum width of the no-output banner's hint text before wrapping.
const BANNER_TEXT_MIN_W: f32 = 140.0;
/// Top inset for floating toast notices so they sit cleanly below the 36px titlebar.
const TOAST_TOP_OFFSET: f32 = 44.0;

pub(super) fn status_content(ui: Ui) -> AnyView {
    enum Line {
        Error(String),
        Alert(String),
        Empty,
    }
    // Notices show as toasts above this line; queued count shows on the floating playback pill.
    let key = move || {
        let diag = ui.status.diagnostics.with(|d| d.first().cloned());
        (diag, ui.input.draft_alerts.get(), ui.chrome.locale.get())
    };
    let line = dynamic(key, move |k| {
        let (diag, alerts, locale) = k.clone();
        let line = if let Some(d) = diag {
            Line::Error(d)
        } else if !alerts.is_empty() {
            // A few words name it; the rest are only counted.
            const SHOWN: usize = 3;
            let mut words = alerts[..alerts.len().min(SHOWN)].join(" · ");
            if alerts.len() > SHOWN {
                words.push_str(&format!(" +{}", alerts.len() - SHOWN));
            }
            Line::Alert(I18N.tr_in(locale, "text-match-alert-chip", &[("words", words.into())]))
        } else {
            Line::Empty
        };
        match line {
            Line::Error(text) => widget(
                Text::new(text)
                    .style(Type::Small.style())
                    .truncating()
                    .color(SemanticColorRole::Danger),
            )
            .into_any(),
            // Only a hint: the line can still be sent as it is.
            Line::Alert(text) => crate::ui::kit::badge(text, Tone::Warning),
            Line::Empty => widget(Stack::row(0.0)).into_any(),
        }
    })
    // A chip or an error arrives on the `enter` token.
    .transition(super::super::motion::enter());
    widget(Stack::bar(0.0).align(AlignSpec::Center).with_layout(|l| {
        l.width = Some(LengthSpec::Px(0.0));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
    }))
    .key("input-status")
    .children(line)
    .into_any()
}

/// Banner shown when Twitch live chat outgoing sync is active.
fn twitch_outgoing_banner(ui: Ui) -> AnyView {
    dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.chat.twitch.get().connection.clone(),
            )
        },
        move |(_, connection)| {
            let channel = match connection {
                nanatype_chat::twitch::ConnectionState::Connected(room) => {
                    format!("#{}", room.login)
                }
                _ => ui.chrome.settings.with(|s| {
                    let ch = s.integrations.twitch.channel.trim();
                    if ch.is_empty() {
                        "Twitch".to_owned()
                    } else {
                        format!("#{ch}")
                    }
                }),
            };
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .key("input-twitch-outgoing-banner")
            .children((
                widget(
                    Stack::row(0.0)
                        .wrap(true)
                        .gap_step(gap::step::TIGHT)
                        .padding_step(inset::step::BAR_X, inset::step::CHIP_Y)
                        .surface(SemanticColorRole::AccentSoft)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    kit::status_dot(Tone::Accent),
                    widget(Stack::row(0.0).with_layout(|l| {
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(BANNER_TEXT_MIN_W));
                    }))
                    .children(widget(
                        Text::new(ui.tr("wb-twitch-outgoing-hint", &[("channel", channel.into())]))
                            .style(Type::Small.style())
                            .color(SemanticColorRole::AccentOnSoft),
                    )),
                    widget(
                        Button::new(ui.now_t("wb-twitch-outgoing-stop"))
                            .kind(ButtonKind::Subtle)
                            .size(ControlSize::Small),
                    )
                    .key("input-twitch-outgoing-stop")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Twitch(crate::msg::TwitchMsg::SendToggle));
                    }),
                )),
                kit::rule(),
            ))
            .into_any()
        },
    )
    .visible(move || ui.chat.twitch.with(|t| t.sending))
    .into_any()
}

/// "Replying to": the quoted chat message the next line answers, with a
/// button that drops it.
fn reply_bar(ui: Ui) -> AnyView {
    dynamic(
        move || (ui.chat.reply.get(), ui.chrome()),
        move |(reply, _)| {
            let Some(reply) = reply else {
                return widget(Stack::row(0.0)).into_any();
            };
            let mut label = Type::Overline.style();
            {
                let l = Arc::make_mut(&mut label.layout);
                l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
                l.flex_shrink = Some(1.0);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.max_width = Some(LengthSpec::Percent(45.0));
            }
            // The accent, darkened where it would not read as text.
            label.foreground = Some(SemanticColorRole::AccentOnSoft);
            let mut body = Type::Caption.style();
            body.foreground = Some(SemanticColorRole::Muted);
            let mut cancel_btn = IconButton::new(ti::X, ui.now_t("chat-reply-cancel"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("chat-reply-cancel"));
            Arc::make_mut(&mut cancel_btn.style.layout).flex_shrink = Some(0.0);
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .surface(SemanticColorRole::Selected)
                    .radius(RadiusTier::Full)
                    .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.overflow_x = nana_ui_core::OverflowSpec::Hidden;
                    }),
            )
            .children((
                widget(
                    Text::new(I18N.tr_in(
                        ui.chrome.locale.get_untracked(),
                        "chat-replying",
                        &[("name", reply.user.name.as_str().into())],
                    ))
                    .style(label)
                    .truncating(),
                ),
                super::super::danmaku::asset_avatar(
                    *ui,
                    reply.user.avatar.as_ref().map(ToString::to_string),
                    &reply.user.name,
                    REPLY_AVATAR,
                    crate::ui::kit::theme::palette(ui.chrome())
                        .accent
                        .as_rgba_array(),
                ),
                widget(Stack::row(0.0).with_layout(|l| {
                    l.width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.overflow_x = nana_ui_core::OverflowSpec::Hidden;
                }))
                .children(widget(
                    Text::new(reply.text.clone()).style(body).truncating(),
                )),
                widget(cancel_btn)
                    .key("input-reply-cancel")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Chat(ChatMsg::ClearReply))
                    }),
            ))
            .into_any()
        },
    )
    .into_any()
}

/// Gentle no-output banner surfaced when `Cmd::Send` runs while both display overlay & display output are off.
fn no_output_banner(ui: Ui) -> AnyView {
    dynamic(
        move || ui.chrome.locale.get(),
        move |_| {
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .key("input-no-output-banner")
            .children((
                widget(
                    Stack::row(0.0)
                        .wrap(true)
                        .gap_step(gap::step::TIGHT)
                        .padding_step(inset::step::BAR_X, inset::step::CHIP_Y)
                        .surface(SemanticColorRole::Subtle)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .children((
                    widget(
                        IconGlyph::new(ti::INFO_CIRCLE)
                            .size(icon::SM)
                            .role(SemanticColorRole::Warning)
                            .decorative(),
                    ),
                    widget(Stack::row(0.0).with_layout(|l| {
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(BANNER_TEXT_MIN_W));
                    }))
                    .children(widget(
                        Text::new(ui.now_t("wb-no-output-hint")).style(Type::Small.style()),
                    )),
                    widget(
                        Button::new(ui.now_t("wb-no-output-open-display"))
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Small),
                    )
                    .key("input-no-output-open-display")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Overlay(
                            OverlayId::Display,
                        ))));
                        cx.dispatch_program_all(Msg::Window(WindowMsg::DismissNoOutputHint));
                    }),
                    widget(
                        Button::new(ui.now_t("wb-no-output-connect-obs"))
                            .kind(ButtonKind::Subtle)
                            .size(ControlSize::Small),
                    )
                    .key("input-no-output-connect-obs")
                    .on_cx(move |_, _: &Activate, cx| {
                        InputPopupPanel::Output.show(cx);
                        cx.dispatch_program_all(Msg::Window(WindowMsg::DismissNoOutputHint));
                    }),
                    widget(
                        IconButton::new(ti::X, ui.now_t("close-prompt-cancel"))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("input-no-output-dismiss")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Window(WindowMsg::DismissNoOutputHint));
                    }),
                )),
                kit::rule(),
            ))
            .into_any()
        },
    )
    .visible(move || ui.input.no_output_hint.get())
    .into_any()
}

/// Auto-surfacing floating playback control pill (absolutely positioned so
/// showing or hiding playback controls never shifts layout).
fn playback_pill(ui: Ui) -> AnyView {
    let active = move || {
        ui.status.playback.get() != nanatype_core::PlaybackStatus::Idle
            || ui.status.queued.get() > 0
    };
    let pill_body = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.status.playback.get(),
                ui.status.queued.get(),
            )
        },
        move |(_, status, queued)| {
            use nanatype_core::PlaybackStatus;
            let (status_key, tone) = match *status {
                PlaybackStatus::Mirroring => ("wb-playback-mirroring", Tone::Warning),
                PlaybackStatus::Paused => ("wb-playback-paused", Tone::Warning),
                PlaybackStatus::Completed if *queued > 0 => ("wb-playback-waiting", Tone::Accent),
                PlaybackStatus::Completed => ("wb-playback-completed", Tone::Neutral),
                PlaybackStatus::Playing => ("wb-playback-playing", Tone::Accent),
                PlaybackStatus::Idle => ("wb-playback-waiting", Tone::Accent),
            };
            let show_continue = matches!(
                *status,
                PlaybackStatus::Playing | PlaybackStatus::Paused | PlaybackStatus::Idle
            ) || (*status == PlaybackStatus::Completed && *queued > 0);
            let show_skip = matches!(*status, PlaybackStatus::Playing | PlaybackStatus::Paused);
            let show_replay = *status == PlaybackStatus::Completed && *queued == 0;
            let continue_kind = if *status == PlaybackStatus::Paused {
                ButtonKind::Primary
            } else {
                ButtonKind::Subtle
            };
            widget(
                Stack::row(0.0)
                    .wrap(true)
                    .gap_step(gap::step::TIGHT)
                    .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                    .surface(SemanticColorRole::Surface)
                    .border(SemanticColorRole::BorderStrong, kit::HAIRLINE)
                    .radius(RadiusTier::Full)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.pointer_events = Some(PointerEventsSpec::Auto);
                    }),
            )
            .key("input-playback-pill")
            .children((
                kit::status_dot(tone),
                widget(
                    Text::new(ui.now_t(status_key))
                        .style({
                            let mut st = Type::Small.style();
                            Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                            st
                        })
                        .color(SemanticColorRole::Text)
                        .truncating(),
                ),
                (*queued > 0).then(|| {
                    kit::badge(
                        ui.tr("status-queued-chip", &[("position", (*queued).into())]),
                        Tone::Accent,
                    )
                }),
                show_continue.then(|| {
                    widget(
                        Button::new(ui.now_t("hotkeys-continue"))
                            .icon(ti::PLAYER_PLAY)
                            .icon_size(icon::SM)
                            .kind(continue_kind)
                            .size(ControlSize::Small),
                    )
                    .key("input-playback-continue")
                    .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Core(Cmd::Continue)))
                }),
                show_skip.then(|| {
                    widget(
                        Button::new(ui.now_t("hotkeys-skip"))
                            .icon(ti::PLAYER_SKIP_FORWARD)
                            .icon_size(icon::SM)
                            .kind(ButtonKind::Subtle)
                            .size(ControlSize::Small),
                    )
                    .key("input-playback-skip")
                    .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Core(Cmd::Skip)))
                }),
                show_replay.then(|| {
                    widget(
                        Button::new(ui.now_t("hotkeys-replay"))
                            .icon(ti::REFRESH)
                            .icon_size(icon::SM)
                            .kind(ButtonKind::Subtle)
                            .size(ControlSize::Small),
                    )
                    .key("input-playback-replay")
                    .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Core(Cmd::Replay)))
                }),
                crate::ui::kit::vrule(),
                widget(
                    Button::new(ui.now_t("hotkeys-clear"))
                        .icon(ti::TRASH)
                        .icon_size(icon::SM)
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small),
                )
                .key("input-playback-clear")
                .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::Core(Cmd::ClearDisplay))),
            ))
            .into_any()
        },
    );

    const PLAYBACK_PILL_BOTTOM_OFFSET: f32 = 6.0;
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .justify(JustifySpec::End)
            .with_layout(|l| {
                l.position = PositionSpec::Absolute;
                l.offset_bottom = Some(LengthSpec::Px(PLAYBACK_PILL_BOTTOM_OFFSET));
                l.offset_left = Some(LengthSpec::Px(inset::BAR_Y));
                l.offset_right = Some(LengthSpec::Px(inset::BAR_Y));
                l.pointer_events = Some(PointerEventsSpec::None);
            }),
    )
    .key("input-playback-pill-host")
    .visible(active)
    .children(pill_body)
    .into_any()
}

fn chat_expanded(ui: Ui) -> bool {
    !ui.chrome.settings.with(|s| s.general.onboarding_done) || ui.input.chat_open.get()
}

/// The draft inside the composer card, its events sent to the session.
fn editor_area(ui: Ui, editor: EntityRef<RichTextEditor>) -> AnyView {
    editor_view::editor_area_responsive(
        *ui,
        editor,
        move || !chat_expanded(ui),
        move |event| {
            Some(match event {
                EditorEvent::Context { x, y, keyboard } => {
                    Msg::Host(HostMsg::EditorContext { x, y, keyboard })
                }
                EditorEvent::Changed(rich) => {
                    ui.input.draft_fence.with_untracked(|f| f.bump_version());
                    Msg::Editor(EditorMsg::Changed(rich))
                }
                EditorEvent::Selection(selection) => Msg::Editor(EditorMsg::Selection(selection)),
                EditorEvent::Paste => Msg::Editor(EditorMsg::Paste),
            })
        },
    )
}

/// The IM-style Input Workbench: custom 36px titlebar, inline onboarding or
/// collapsible danmaku feed, and floating rounded composer card with compact
/// toolbar, auto-grow (or full-height when chat is collapsed) editor, and slim action row.
pub fn input_window(ui: Ui) -> WithRefs<impl IntoView, (EditorRef, ToastsRef)> {
    let editor = entity_ref::<RichTextEditor>();
    let toasts = entity_ref::<nana_ui::runtime::ToastStack>();
    let editor_focused = signal(false);

    let title_bar = widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.flex_shrink = Some(0.0);
    }))
    .children((super::top_bar::title_bar(ui), kit::rule()));

    let onboarding_stage = widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(MIN_CHAT_PANE_H));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
    }))
    .key("input-onboarding-stage")
    .visible(move || !ui.chrome.settings.with(|s| s.general.onboarding_done))
    .children(super::onboarding::inline_stage(ui));

    let chat_pane = widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(MIN_CHAT_PANE_H));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
    }))
    .key("input-chat-pane")
    .visible(move || {
        ui.chrome.settings.with(|s| s.general.onboarding_done) && ui.input.chat_open.get()
    })
    .children(super::super::danmaku::chat_feed_body(ui));

    let reply_row = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::BAR_X, inset::step::CHIP_Y)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(0.0);
            }),
    )
    .key("input-reply-row")
    .visible(move || ui.chat.reply.with(Option::is_some))
    .children(reply_bar(ui));

    let apply_expand = |l: &mut nana_ui_core::LayoutStyle, expand: bool| {
        l.min_width = Some(LengthSpec::Px(0.0));
        if expand {
            l.height = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
        } else {
            l.height = None;
            l.min_height = None;
            l.flex_grow = Some(0.0);
            l.flex_shrink = Some(0.0);
        }
    };

    let editor_frame = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::BAR_X, inset::step::TIGHT)
            .with_layout(|l| apply_expand(l, false)),
    )
    .key("input-editor-frame")
    .bind(move |s: &mut Stack| {
        let expand = !chat_expanded(ui);
        let mut next = s.node_style();
        apply_expand(Arc::make_mut(&mut next.layout), expand);
        if s.node_style() != next {
            *s.layout_mut() = Arc::unwrap_or_clone(next.layout);
        }
    })
    .children(editor_area(ui, editor));

    let pill_anchor_outside = widget(Stack::row(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.position = PositionSpec::Relative;
        l.height = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
        l.pointer_events = Some(PointerEventsSpec::None);
    }))
    .visible(move || chat_expanded(ui))
    .children(playback_pill(ui));

    let pill_anchor_inside = widget(Stack::row(0.0).width(LengthSpec::Fill).with_layout(|l| {
        l.position = PositionSpec::Relative;
        l.height = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
        l.pointer_events = Some(PointerEventsSpec::None);
    }))
    .visible(move || !chat_expanded(ui))
    .children(playback_pill(ui));

    let composer_card = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .surface(SemanticColorRole::Surface)
            .radius(RadiusTier::Lg)
            .border(SemanticColorRole::BorderSoft, kit::HAIRLINE)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(0.0);
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }),
    )
    .key("input-composer-card")
    .on(move |e: &FocusWithinChanged| {
        editor_focused.set_if_changed(e.focused);
    })
    .bind(move |s: &mut Stack| {
        let coach = super::onboarding::is_target(ui, super::onboarding::CoachTarget::Composer);
        let focused = editor_focused.get();
        let expand = !chat_expanded(ui);
        let base = Stack::column(0.0)
            .width(LengthSpec::Fill)
            .surface(SemanticColorRole::Surface)
            .radius(RadiusTier::Lg)
            .with_layout(move |l| {
                apply_expand(l, expand);
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            });
        *s = if coach {
            base.border(SemanticColorRole::Accent, super::onboarding::COACH_RING)
        } else if focused {
            base.border(SemanticColorRole::BorderStrong, kit::HAIRLINE)
        } else {
            base.border(SemanticColorRole::BorderSoft, kit::HAIRLINE)
        };
    })
    .children((
        toolbar(ui),
        reply_row,
        editor_frame,
        pill_anchor_inside,
        workspace::footer(ui),
    ));

    let composer_wrap = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::BAR_Y, inset::step::BAR_Y)
            .with_layout(|l| apply_expand(l, false)),
    )
    .bind(move |s: &mut Stack| {
        let expand = !chat_expanded(ui);
        let mut next = s.node_style();
        apply_expand(Arc::make_mut(&mut next.layout), expand);
        if s.node_style() != next {
            *s.layout_mut() = Arc::unwrap_or_clone(next.layout);
        }
    })
    .children((pill_anchor_outside, composer_card));

    let view = widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }),
    )
    .key("input-window")
    .bind(move |root: &mut Stack| {
        let (lo, hi) = nanatype_settings::INPUT_OPACITY;
        let op = ui
            .chrome
            .settings
            .with(|s| s.general.input_opacity)
            .clamp(lo, hi);
        let translucent = !crate::windows::debug_opaque() && op < 1.0 - 1e-4;
        let base = Stack::fill_column(0.0).surface(SemanticColorRole::Background);
        let mut next = if translucent {
            base.radius(RadiusTier::Lg)
                .border(SemanticColorRole::BorderStrong, kit::HAIRLINE)
        } else {
            base
        };
        {
            let l = next.layout_mut();
            l.position = PositionSpec::Relative;
            l.overflow_x = OverflowSpec::Hidden;
            l.overflow_y = OverflowSpec::Hidden;
            l.opacity = translucent.then_some(op);
        }
        *root = next;
    })
    .on(move |event: &SizeChanged| {
        if ui.input.width.get_untracked() != event.width {
            ui.input.width.set(event.width);
        }
        if ui.input.height.get_untracked() != event.height {
            ui.input.height.set(event.height);
        }
    })
    .children((
        (
            title_bar,
            no_output_banner(ui),
            twitch_outgoing_banner(ui),
            super::script::bar(ui),
        ),
        (
            onboarding_stage,
            chat_pane,
            super::super::speech::status(ui),
            composer_wrap,
        ),
        (
            widget(nana_ui::runtime::OverlayHost::new())
                .css(nana_ui::runtime::view::css! { position: absolute; inset: 0; })
                .children((
                    super::close_dialog::dialog(ui),
                    crate::ui::playbook::overlay_dialog(ui),
                )),
            completion::popup(ui),
            super::super::feedback::toast_stack_top(toasts, TOAST_TOP_OFFSET, 2),
        ),
    ));
    with_refs(view, (editor, toasts))
}
