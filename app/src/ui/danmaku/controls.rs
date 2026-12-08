use super::*;
use crate::ui::{I18N, input::popup, settings, twitch};

fn filter_toggle(
    ui: Ui,
    icon: nana_ui::runtime::Icon,
    key: &'static str,
    get: fn(&ChatFilter) -> bool,
    set: fn(&mut ChatFilter, bool),
) -> AnyView {
    widget(
        IconButton::new(icon, ui.now_t(key))
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t(key)),
    )
    .bind(move |b: &mut IconButton| {
        let on = ui.settings.with(|s| get(&s.integrations.chat.panel));
        if b.selected != on {
            b.selected = on;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Edit(Box::new(move |s: &mut Settings| {
            let f = &mut s.integrations.chat.panel;
            let on = get(f);
            set(f, !on);
        })))
    })
    .into_any()
}

pub fn chat_status_strip(ui: Ui) -> AnyView {
    let dot = widget(crate::ui::kit::dot_frame().with_layout(|l| {
        l.flex_shrink = Some(0.0);
        l.pointer_events = Some(PointerEventsSpec::None);
    }))
    .bind(move |s: &mut Stack| {
        *s = crate::ui::kit::dot_frame().surface(chat_tone(ui).role());
        let l = s.layout_mut();
        l.flex_shrink = Some(0.0);
        l.pointer_events = Some(PointerEventsSpec::None);
    });
    let mut status_style = Type::Micro.style();
    Arc::make_mut(&mut status_style.layout).pointer_events = Some(PointerEventsSpec::None);
    let status = widget(
        Text::new("")
            .style(status_style)
            .color(SemanticColorRole::Muted)
            .truncating(),
    )
    .bind(move |t: &mut Text| {
        let mut parts = Vec::new();
        if ui.settings.with(|s| s.integrations.twitch.enabled) {
            parts.push(format!(
                "{}: {}",
                ui.now_t("settings-twitch"),
                twitch::connection(ui)
            ));
        }
        let (blive, laplace, comet) = ui.settings.with(|s| {
            let i = &s.integrations;
            let rooms = i.comet_rooms();
            (
                i.blivechat_on(),
                i.laplace_on(),
                rooms.bilibili || rooms.others,
            )
        });
        ui.chat.source.with(|cs| {
            if blive {
                let label = ui.now_t("settings-blivechat");
                parts.push(format!(
                    "{label}: {}",
                    cs.get(crate::ui::BliveFeedKind::Blivechat).text
                ));
            }
            if laplace {
                let label = ui.now_t("settings-laplace");
                parts.push(format!(
                    "{label}: {}",
                    cs.get(crate::ui::BliveFeedKind::Laplace).text
                ));
            }
            if comet {
                parts.push(cs.get(crate::ui::BliveFeedKind::Comet).text.clone());
            }
        });
        let v = if parts.is_empty() {
            ui.now_t("dock-tab-chat")
        } else {
            parts.join(" · ")
        };
        if t.value != v {
            t.value = v;
        }
    });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .with_layout(|l| {
                l.flex_shrink = Some(1.0);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.overflow_x = OverflowSpec::Hidden;
                l.hit_test = Some(HitTestBehavior::Drag);
                l.pointer_events = Some(PointerEventsSpec::None);
            }),
    )
    .key("input-chat-status")
    .children((
        dot,
        widget(Stack::row(0.0).with_layout(|l| {
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Hidden;
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .children(status),
    ))
    .into_any()
}

/// Scroll the Input workbench's live chat feed so keyboard-selected `target`
/// (`Alt+Up/Down`) stays visible even inside virtualized rows.
pub fn sync_chat_target(
    ui: Ui,
    doc: &mut nana_ui::runtime::RuntimeDocument,
    last: &mut Option<u64>,
) {
    let target = ui.chat.target.get_untracked();
    if *last == target {
        return;
    }
    *last = target;
    let Some(scroll_id) = ui.chat.scroll.get_untracked() else {
        return;
    };
    let scroll = nana_ui::runtime::Entity::<ScrollView>::from_stable_id(scroll_id);
    let Some(seq) = target else {
        let _ = doc.context_mut().set_scroll_follow_end(scroll, true);
        return;
    };
    let _ = doc.context_mut().set_scroll_follow_end(scroll, false);
    let row_id = ui.chat.row_nodes.with_untracked(|map| {
        map.lock()
            .ok()
            .and_then(|g| g.get(&seq).and_then(|(_, nr)| nr.get_untracked()))
    });
    if let Some(row_id) = row_id {
        let _ = doc.context_mut().scroll_into_view(scroll, row_id, 8.0);
        return;
    }
    let idx = ui
        .chat
        .feed_seqs
        .with_untracked(|seqs| seqs.iter().position(|entry| *entry == Some(seq)));
    if let Some(idx) = idx {
        let _ = doc.context_mut().scroll_to(
            scroll,
            nana_ui::runtime::ScrollOffset {
                x: 0.0,
                y: idx as f32 * ROW_ESTIMATE_H,
            },
        );
    }
}

/// Toggle button in the Input titlebar that expands or collapses the upper live chat pane.
pub fn chat_collapse_button(ui: Ui) -> AnyView {
    let initial_open = ui.input.chat_open.get_untracked();
    let initial_key = if initial_open {
        "wb-chat-collapse"
    } else {
        "wb-chat-expand"
    };
    let mut btn = IconButton::new(
        if initial_open {
            ti::CHEVRON_UP
        } else {
            ti::CHEVRON_DOWN
        },
        ui.now_t(initial_key),
    )
    .size(ControlSize::Small)
    .with_tooltip(ui.now_t(initial_key));
    const COLLAPSE_BTN_SIZE: f32 = 24.0;
    {
        let l = Arc::make_mut(&mut btn.style.layout);
        l.width = Some(LengthSpec::Px(COLLAPSE_BTN_SIZE));
        l.min_width = Some(LengthSpec::Px(COLLAPSE_BTN_SIZE));
        l.height = Some(LengthSpec::Px(COLLAPSE_BTN_SIZE));
        l.min_height = Some(LengthSpec::Px(COLLAPSE_BTN_SIZE));
        l.padding_left = Some(LengthSpec::Px(0.0));
        l.padding_right = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
    }
    widget(btn)
        .key("input-chat-toggle")
        .bind(move |b: &mut IconButton| {
            let onboarding_done = ui.settings.with(|s| s.general.onboarding_done);
            b.disabled = !onboarding_done;
            let open = ui.input.chat_open.get();
            let next_icon = if open {
                ti::CHEVRON_UP
            } else {
                ti::CHEVRON_DOWN
            };
            if b.icon != next_icon {
                b.icon = next_icon;
            }
            let key = if open {
                "wb-chat-collapse"
            } else {
                "wb-chat-expand"
            };
            let label: Arc<str> = I18N.t_in(ui.locale.get(), key).into();
            if b.label != label {
                b.label = Arc::clone(&label);
            }
            let tip = Some(nana_ui::runtime::IconButtonTooltip {
                label,
                config: Default::default(),
            });
            if b.tooltip != tip {
                b.tooltip = tip;
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            if ui.settings.with_untracked(|s| s.general.onboarding_done) {
                cx.dispatch_program_all(Msg::Chat(ChatMsg::Toggle));
            }
        })
        .into_any()
}

/// Filter & clear popover button placed in the Input window's titlebar.
pub fn chat_filter_button(ui: Ui) -> AnyView {
    let label = ui.now_t("chat-filter");
    let btn = IconButton::new(ti::FILTER, label.clone())
        .size(ControlSize::Small)
        .with_tooltip(label.clone());
    let tooltip = btn.tooltip.clone();
    let base_style = btn.style.clone();
    let face = widget(btn)
        .key("input-chat-filter")
        .bind(move |b: &mut IconButton| {
            let on = popup::is_panel_active(ui, crate::ui::InputPopupPanel::ChatFilter);
            let tip = if on { None } else { tooltip.clone() };
            if b.tooltip != tip {
                b.tooltip = tip;
            }
            popup::sync_icon_trigger_active(b, on, &base_style, false);
        })
        .on_cx(move |_, _: &Activate, cx| {
            crate::ui::InputPopupPanel::ChatFilter.toggle(ui, cx);
        })
        .into_any();
    popup::single_popover(
        ui,
        crate::ui::InputPopupPanel::ChatFilter,
        label,
        PopoverPlacement::Bottom,
        nana_ui::runtime::PopoverAlignment::Start,
        face,
    )
}

/// What the list lets through and how it looks, behind the titlebar's filter popover.
pub(in crate::ui) fn filters_body(ui: Ui) -> AnyView {
    let settings_btn = widget(
        IconButton::new(ti::SETTINGS, ui.now_t("window-settings"))
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("window-settings")),
    )
    .on_cx(move |_, _: &Activate, cx| {
        crate::ui::InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            page: settings::Page::DanmakuHistory,
            subtab: 1,
            advanced: false,
        }));
    })
    .into_any();
    let connect_btn = widget(
        Button::new(ui.now_t("wb-chat-connect-platform"))
            .icon(ti::EXTERNAL_LINK)
            .icon_size(crate::ui::kit::icon::SM)
            .kind(nana_ui::ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-chat-filter-connect")
    .on_cx(move |_, _: &Activate, cx| {
        crate::ui::InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            page: settings::Page::DanmakuHistory,
            subtab: 0,
            advanced: false,
        }));
    });
    widget(Stack::column(0.0).gap_step(gap::step::CONTROL))
        .children((
            widget(Stack::row(0.0).gap_step(gap::step::TIGHT)).children((
                filter_toggle(
                    ui,
                    ti::MESSAGE_CIRCLE,
                    "chat-filter-text",
                    |f| f.text,
                    |f, v| f.text = v,
                ),
                filter_toggle(
                    ui,
                    ti::COIN,
                    "chat-filter-super-chat",
                    |f| f.super_chat,
                    |f, v| f.super_chat = v,
                ),
                filter_toggle(
                    ui,
                    ti::GIFT,
                    "chat-filter-gift",
                    |f| f.gift,
                    |f, v| f.gift = v,
                ),
                filter_toggle(
                    ui,
                    ti::CROWN,
                    "chat-filter-member",
                    |f| f.member,
                    |f, v| f.member = v,
                ),
                widget(Stack::spacer()),
                action(ui, ti::TRASH, "chat-clear", || Msg::Chat(ChatMsg::Clear)),
                settings_btn,
            )),
            settings::chat_panel_style(ui),
            crate::ui::kit::rule(),
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Fill)
                    .align(AlignSpec::Center),
            )
            .children((connect_btn, widget(Stack::spacer()))),
        ))
        .into_any()
}

/// Any chat source has somewhere to read from.
pub fn chat_configured(s: &Settings) -> bool {
    let bili_ready = s.integrations.bilibili.enabled
        && match s.integrations.bilibili.source {
            nanatype_settings::BilibiliSource::Comet => true,
            nanatype_settings::BilibiliSource::Link => match s.integrations.bilibili.link {
                nanatype_settings::BilibiliLink::Blivechat => {
                    s.integrations.blivechat.room_kind == nanatype_settings::BliveRoomKind::AuthCode
                        || !s.integrations.blivechat.room_id.trim().is_empty()
                }
                nanatype_settings::BilibiliLink::Laplace => {
                    !s.integrations.laplace.url.trim().is_empty()
                }
            },
            _ => false,
        };
    bili_ready
        || s.integrations.comet.other_platforms
        || (s.integrations.twitch.enabled && !s.integrations.twitch.channel.is_empty())
}
