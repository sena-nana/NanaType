//! The chat panel: live chat for the streamer to read and
//! answer. The operator can choose compact rows or neutral history cards.
//! Both presentations share hover/focus actions and the same retained feed.
//!
//! Each message has two buttons: **@** puts a label with the viewer's avatar
//! and name at the editor's caret; **reply** only quotes the message above
//! the line that is sent next, preserving the draft and caret.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, IntoView, Signal, computed, dynamic, each_virtual, node_ref, signal, widget,
};
use nana_ui::runtime::{
    Activate, Button, FocusWithinChanged, IconButton, PointerHoverChanged, RichTextView,
    ScrollAxes, ScrollView, SizeChanged, Stack, Text, UserScroll,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{
    AlignSpec, HitTestBehavior, JustifySpec, LengthSpec, OverflowSpec, PointerEventsSpec,
    PopoverPlacement, SemanticColorRole,
};
use nanatype_settings::{ChatFilter, ChatPanelStyle, Settings};

use super::Ui;
use super::history;
use super::rich::{Env, Look, MentionLook, to_rich};
use crate::chat::ChatMessage;
use crate::msg::{ChatMsg, Msg, WindowMsg};
use crate::skin_theme::rgba8;
use crate::ui::kit::theme::palette;
use crate::ui::kit::{Tone, Type, gap, inset};

mod controls;
mod row;

pub use controls::*;
use row::RowSource;
pub use row::*;

const ROW_ESTIMATE_H: f32 = 56.0;

/// Connection state, for the dot in the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Off,
    Connecting,
    Connected,
    Error,
}

impl Link {
    /// How the link's dot and badge are coloured.
    pub fn tone(self) -> Tone {
        match self {
            Self::Off => Tone::Off,
            Self::Connecting => Tone::Warning,
            Self::Connected => Tone::Success,
            Self::Error => Tone::Danger,
        }
    }
}

/// Retains first-observed order across filtering, reveal updates and image loads.
#[derive(Default)]
struct Feed {
    order: HashMap<RowSource, u64>,
    next: u64,
}
impl Feed {
    fn update(
        &mut self,
        chat: &[Arc<ChatMessage>],
        history: &[Arc<nanatype_core::HistoryRow>],
        filter: &ChatFilter,
    ) -> Vec<RowSource> {
        let mut all: Vec<_> = chat
            .iter()
            .map(|m| (RowSource::Chat(m.seq), m.at))
            .chain(
                history
                    .iter()
                    .filter(|r| r.item.kind == nanatype_model::SourceKind::Typewriter)
                    .map(|r| (RowSource::History(r.key), r.item.at)),
            )
            .collect();
        let present: HashSet<_> = all.iter().map(|(k, _)| *k).collect();
        self.order.retain(|k, _| present.contains(k));
        all.sort_by_key(|(k, at)| (*at, *k));
        for (key, _) in &all {
            self.order.entry(*key).or_insert_with(|| {
                let n = self.next;
                self.next += 1;
                n
            });
        }
        let allowed: HashSet<_> = shown(chat, filter)
            .into_iter()
            .map(RowSource::Chat)
            .collect();
        let mut out: Vec<_> = all
            .into_iter()
            .map(|(k, _)| k)
            .filter(|k| matches!(k, RowSource::History(_)) || allowed.contains(k))
            .collect();
        out.sort_by_key(|k| self.order[k]);
        out
    }
}

/// One dot for every source: green while any is connected, then amber while
/// any connects, red when one failed, grey when all are off.
pub fn combined_link(links: &[Link]) -> Link {
    [Link::Connected, Link::Connecting, Link::Error]
        .into_iter()
        .find(|want| links.contains(want))
        .unwrap_or(Link::Off)
}

/// Aggregate tone across all live chat sources (connected / connecting / error / off).
pub(in crate::ui) fn chat_tone(ui: Ui) -> Tone {
    let links = ui.chat.source.with(|cs| {
        [
            cs.get(crate::ui::BliveFeedKind::Blivechat).link,
            cs.get(crate::ui::BliveFeedKind::Laplace).link,
            cs.get(crate::ui::BliveFeedKind::Comet).link,
            crate::ui::twitch::link(&ui.chat.twitch.get().connection),
        ]
    });
    combined_link(&links).tone()
}

/// Shown when nothing is listed.
fn empty(ui: Ui) -> AnyView {
    widget(
        Stack::column(0.0)
            .padding_step(inset::step::PAGE, inset::step::PAGE)
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.flex_grow = Some(1.0)),
    )
    .children(dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.chrome.settings.with(|s| chat_configured(s)),
            )
        },
        move |(_, configured)| {
            if *configured {
                return crate::ui::kit::empty_card(
                    ui,
                    ti::MESSAGE_CIRCLE,
                    "chat-empty",
                    "chat-empty-waiting-body",
                );
            }
            let connect_btn = widget(
                Button::new(ui.now_t("wb-connect-platform"))
                    .icon(ti::EXTERNAL_LINK)
                    .kind(nana_ui::ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("chat-empty-connect")
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                    route: crate::ui::settings::SettingsRoute::DanmakuHistory(
                        crate::ui::settings::DanmakuHistoryTab::Platforms,
                    ),
                    advanced: false,
                }));
            })
            .into_any();
            let collapse_btn = widget(
                Button::new(ui.now_t("wb-chat-hide-pane"))
                    .icon(ti::CHEVRON_UP)
                    .kind(nana_ui::ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("chat-empty-collapse")
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Chat(ChatMsg::Toggle));
            })
            .into_any();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .key("chat-empty-welcome")
            .children((
                crate::ui::kit::icon_tile(ti::MESSAGES, crate::ui::kit::icon::LG, Tone::Neutral),
                widget(
                    Text::new(ui.now_t("wb-chat-idle-welcome"))
                        .style(Type::Caption.style())
                        .color(SemanticColorRole::Muted),
                ),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .justify(JustifySpec::Center),
                )
                .children((connect_btn, collapse_btn)),
            ))
            .into_any()
        },
    ))
    .into_any()
}

/// The keys of the messages the panel lists, oldest first.
pub fn shown(rows: &[Arc<ChatMessage>], filter: &ChatFilter) -> Vec<u64> {
    rows.iter()
        .filter(|m| m.passes(filter))
        .map(|m| m.seq)
        .collect()
}

/// Live chat feed body: the virtualized message list, empty state, and
/// scroll-to-latest button (without its own header bar, as the Input window's
/// custom titlebar hosts the status dot and filter button).
pub fn chat_feed_body(ui: Ui) -> AnyView {
    let feed = Arc::new(Mutex::new(Feed::default()));
    let items = computed(move || {
        let filter = ui
            .chrome
            .settings
            .with(|s| s.integrations.chat.panel.clone());
        let chat = ui.chat.messages.get();
        let history = ui.history.rows_raw.get();
        let out = feed.lock().unwrap().update(&chat, &history, &filter);
        let seqs: Vec<Option<u64>> = out
            .iter()
            .map(|r| match r {
                RowSource::Chat(seq) => Some(*seq),
                RowSource::History(_) => None,
            })
            .collect();
        ui.chat.feed_seqs.set(Arc::new(seqs));
        out
    });
    let follow = ui.chat.follow;
    let scroll = ui.chat.scroll;
    let list = widget(
        ScrollView::new(ScrollAxes::Vertical)
            .follow_end(true)
            .with_layout(|l| {
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
                l.height = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .node_ref(scroll)
    .bind(move |v: &mut ScrollView| v.follow_end = follow.get())
    .on(move |e: &UserScroll| follow.set(e.at_end))
    .children(dynamic(
        move || {
            (
                ui.chat.width.get().round() as i32,
                ui.chrome.chrome_dark.get(),
                ui.chrome.chrome_accent.get(),
                ui.chrome.chrome_contrast.get(),
                ui.chrome.locale.get(),
                ui.chrome.reduced_motion.get(),
            )
        },
        move |(width, _, _, _, _, _)| {
            let width = *width as f32;
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .padding_step(inset::step::CHIP_X, inset::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .bind(move |s: &mut Stack| {
                let pill_active = ui.status.playback.get() != nanatype_core::PlaybackStatus::Idle
                    || ui.status.queued.get() > 0;
                let pad = LengthSpec::Px(if pill_active { 40.0 } else { inset::TIGHT });
                let l = s.layout_mut();
                if l.padding_bottom != Some(pad) {
                    l.padding_bottom = Some(pad);
                }
            })
            .children(
                each_virtual(
                    items,
                    |k: &RowSource| *k,
                    ROW_ESTIMATE_H,
                    move |k| row_view(ui, k, width),
                )
                .measured()
                .overscan(240.0)
                .within(scroll),
            )
            .into_any()
        },
    ));
    widget(Stack::fill_column(0.0).with_layout(|l| {
        l.min_height = Some(LengthSpec::Px(0.0));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
    }))
    .key("input-chat")
    .on(move |e: &SizeChanged| {
        // Rows re-wrap past a few pixels.
        if (ui.chat.width.get_untracked() - e.width).abs() >= 4.0 {
            ui.chat.width.set(e.width);
        }
    })
    .children((
        list.visible(move || !items.with(|i| i.is_empty())),
        widget(Stack::fill_column(0.0).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.min_height = Some(LengthSpec::Px(0.0));
        }))
        .visible(move || items.with(|i| i.is_empty()))
        .children(empty(ui)),
        widget(
            Stack::row(0.0)
                .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
                .justify(JustifySpec::Center)
                .width(LengthSpec::Fill),
        )
        .visible(move || !follow.get() && !items.with(|i| i.is_empty()))
        .children(
            widget(
                Button::new(ui.now_t("chat-latest"))
                    .icon(ti::ARROW_DOWN)
                    .kind(nana_ui::ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .on(move |_: &Activate| follow.set(true)),
        ),
    ))
    .into_any()
}

/// Standalone chat panel (header + feed body) for isolated views and tests.
pub fn chat_panel(ui: Ui) -> AnyView {
    let header = widget(
        Stack::bar(0.0)
            .gap_step(gap::step::TIGHT)
            .height(LengthSpec::Px(crate::ui::kit::CHAT_HEADER_H))
            .padding_step(inset::step::BAR_X, inset::step::CHIP_Y)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .key("input-chat-header")
    .children((
        chat_status_strip(ui),
        widget(Stack::spacer()),
        chat_filter_button(ui),
    ));
    widget(Stack::fill_column(0.0).with_layout(|l| {
        l.min_height = Some(LengthSpec::Px(0.0));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.overflow_x = OverflowSpec::Hidden;
        l.overflow_y = OverflowSpec::Hidden;
    }))
    .children((header, crate::ui::kit::rule(), chat_feed_body(ui)))
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::ChatKind;
    use nanatype_chat::blive::chat::Guard;
    use nanatype_model::{ChatUser, Document};

    fn message(seq: u64, kind: ChatKind) -> Arc<ChatMessage> {
        Arc::new(ChatMessage {
            platform: crate::chat::Platform::Blivechat,
            epoch: 0,
            room: String::new(),
            seq,
            id: seq.to_string(),
            kind,
            user: ChatUser::default(),
            guard: Guard::None,
            owner: false,
            admin: false,
            medal_level: 0,
            medal_name: String::new(),
            doc: Document::plain("hi"),
            at: 1,
        })
    }

    #[test]
    fn the_panel_lists_what_its_filter_lets_through() {
        let rows = vec![
            message(1, ChatKind::Text),
            message(2, ChatKind::SuperChat { price: 30 }),
            message(
                3,
                ChatKind::Gift {
                    name: "x".into(),
                    num: 1,
                    coin: 0,
                },
            ),
        ];
        assert_eq!(shown(&rows, &ChatFilter::default()), [1, 2, 3]);
        let filter = ChatFilter {
            text: false,
            min_gift_coin: 1,
            ..ChatFilter::default()
        };
        assert_eq!(shown(&rows, &filter), [2]);
    }
    #[test]
    fn feed_keeps_disjoint_ids_and_order_across_filtering_and_late_updates() {
        use nanatype_model::{HistoryItem, SourceId, SourceKind};
        let chat = vec![
            message(1, ChatKind::Text),
            message(2, ChatKind::SuperChat { price: 30 }),
        ];
        let history = vec![Arc::new(nanatype_core::HistoryRow {
            key: 1,
            item: HistoryItem {
                source: SourceId::local(),
                kind: SourceKind::Typewriter,
                line: Some(nanatype_model::LineId(1)),
                author: "主播".into(),
                avatar: None,
                doc: Document::plain("hello"),
                at: 2,
                uid: None,
                reply: None,
                event: None,
            },
            reveal: None,
        })];
        let mut feed = Feed::default();
        let all = feed.update(&chat, &history, &ChatFilter::default());
        assert_eq!(
            all,
            [
                RowSource::Chat(1),
                RowSource::Chat(2),
                RowSource::History(1)
            ]
        );
        let hidden = ChatFilter {
            text: false,
            ..Default::default()
        };
        assert_eq!(
            feed.update(&chat, &history, &hidden),
            [RowSource::Chat(2), RowSource::History(1)]
        );
        assert_eq!(feed.update(&chat, &history, &ChatFilter::default()), all);
        let mut changed = history.clone();
        Arc::make_mut(&mut changed[0]).reveal = Some(nanatype_core::Reveal::full(5));
        assert_eq!(feed.update(&chat, &changed, &ChatFilter::default()), all);
        // Clearing the viewer buffer cannot re-add a row from the captured history.
        let mut external = (*changed[0]).clone();
        external.key = 3;
        external.item.kind = SourceKind::Chat;
        changed.push(Arc::new(external));
        assert_eq!(
            feed.update(&[], &changed, &ChatFilter::default()),
            [RowSource::History(1)]
        );
    }
}
