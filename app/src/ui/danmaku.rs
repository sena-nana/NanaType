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

use super::history;
use super::rich::{Env, Look, MentionLook, to_rich};
use super::Ui;
use crate::chat::ChatMessage;
use crate::msg::{ChatMsg, Msg, WindowMsg};
use crate::skin_theme::rgba8;
use crate::ui::kit::theme::palette;
use crate::ui::kit::{Tone, Type, gap, inset};

/// A message's meta line (name, badges, time): one small control high.
const META_LINE_H: f32 = 22.0;
/// A row's reply and mention buttons, by panel style.
const COMPACT_ACTION_H: f32 = 22.0;
const HISTORY_ACTION_H: f32 = 26.0;
/// A message's avatar.
const AVATAR: f32 = 24.0;
/// What the virtual list assumes a row measures before it does.
const ROW_ESTIMATE_H: f32 = 56.0;

/// Disjoint identities keep live chat and local lines from colliding in this feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum RowSource {
    Chat(u64),
    History(u64),
}
impl RowSource {
    fn chat_at(ui: Ui, seq: u64) -> Option<usize> {
        ui.chat_index.with(|index| index.get(&seq).copied())
    }

    fn history_at(ui: Ui, key: u64) -> Option<usize> {
        ui.history_index.with(|index| index.get(&key).copied())
    }

    fn with_doc<R>(self, ui: Ui, f: impl FnOnce(&nanatype_model::Document) -> R) -> Option<R> {
        match self {
            Self::History(key) => {
                let at = Self::history_at(ui, key)?;
                ui.history
                    .with_untracked(|rows| rows.get(at).map(|r| f(r.doc())))
            }
            Self::Chat(seq) => {
                let at = Self::chat_at(ui, seq)?;
                let locale = ui.locale.get_untracked();
                ui.chat.with_untracked(|rows| {
                    rows.get(at).map(|m| {
                        if matches!(m.kind, crate::chat::ChatKind::Text) {
                            f(&m.doc)
                        } else {
                            let doc = m.display_doc(locale);
                            f(&doc)
                        }
                    })
                })
            }
        }
    }
}

struct CompactMeta {
    author: String,
    at: u64,
    avatar: Option<String>,
    reply: Option<(String, String)>,
    metadata: Option<String>,
}

fn compact_meta(ui: Ui, source: RowSource) -> Option<CompactMeta> {
    match source {
        RowSource::History(key) => {
            let at = RowSource::history_at(ui, key)?;
            ui.history.with_untracked(|rows| {
                rows.get(at).map(|row| CompactMeta {
                    author: row.item.author.clone(),
                    at: row.item.at,
                    avatar: row.item.avatar.clone(),
                    reply: row
                        .item
                        .reply
                        .as_ref()
                        .map(|r| (r.user.name.clone(), r.text.clone())),
                    metadata: None,
                })
            })
        }
        RowSource::Chat(seq) => {
            let at = RowSource::chat_at(ui, seq)?;
            ui.chat.with_untracked(|rows| {
                rows.get(at).map(|m| {
                    let mut labels = vec![ui.now_t(m.platform.label_key())];
                    if m.owner {
                        labels.push(ui.now_t("chat-room-owner"));
                    } else if m.admin {
                        labels.push(ui.now_t("chat-moderator"));
                    }
                    if m.guard != nanatype_blive::chat::Guard::None {
                        labels.push(ui.now_t(crate::chat::guard_key(m.guard)));
                    }
                    if m.medal_level > 0 && !m.medal_name.is_empty() {
                        labels.push(format!("{} {}", m.medal_name, m.medal_level));
                    }
                    CompactMeta {
                        author: m.user.name.clone(),
                        at: m.at,
                        avatar: m.user.avatar.as_ref().map(ToString::to_string),
                        reply: None,
                        metadata: (!labels.is_empty()).then(|| labels.join(" · ")),
                    }
                })
            })
        }
    }
}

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

/// A History-style card's horizontal padding.
const HISTORY_PAD_X: f32 = inset::PANEL;
/// Alpha wash applied to paid (Super Chat / gift) chat rows at rest.
const PAID_WASH: f32 = 0.18;

pub use nanatype_frame::ui::avatar::{asset_avatar, reactive_picture};

fn action(
    ui: Ui,
    icon: nana_ui::runtime::Icon,
    key: &str,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    widget(
        IconButton::new(icon, ui.now_t(key))
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t(key)),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
    .into_any()
}

fn row_view(ui: Ui, source: RowSource, width: f32) -> AnyView {
    let hovered = signal(false);
    let focused = signal(false);
    let paid = match source {
        RowSource::Chat(seq) => RowSource::chat_at(ui, seq).and_then(|at| {
            ui.chat
                .with_untracked(|rows| rows.get(at).and_then(|m| crate::chat::paid_color(&m.kind)))
        }),
        RowSource::History(_) => None,
    };
    let content = dynamic(
        move || ui.settings.with(|s| s.integrations.chat.panel_style),
        move |style| {
            let actions = if let RowSource::Chat(seq) = source {
                Some(row_actions(ui, seq, *style, hovered, focused))
            } else {
                None
            };
            match style {
                ChatPanelStyle::Compact => compact_message(ui, source, width, actions),
                ChatPanelStyle::History => widget(
                    Stack::column(0.0)
                        .surface(SemanticColorRole::Surface)
                        .padding_xy(HISTORY_PAD_X, inset::BAR_Y)
                        .radius(nana_ui_core::RadiusTier::Md)
                        .width(LengthSpec::Fill),
                )
                .children(compact_message(
                    ui,
                    source,
                    width - 2.0 * HISTORY_PAD_X,
                    actions,
                ))
                .into_any(),
            }
        },
    );
    let row_ref = matches!(source, RowSource::Chat(_)).then(node_ref);
    if let (RowSource::Chat(seq), Some(nr)) = (source, row_ref) {
        static CHAT_ROW_TOKEN: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(1);
        let token = CHAT_ROW_TOKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ui.chat_row_nodes.with_untracked(|map| {
            if let Ok(mut guard) = map.lock() {
                guard.insert(seq, (token, nr));
            }
        });
        nana_ui::runtime::view::on_cleanup(move || {
            ui.chat_row_nodes.with_untracked(|map| {
                if let Ok(mut guard) = map.lock()
                    && guard.get(&seq).is_some_and(|(t, _)| *t == token)
                {
                    guard.remove(&seq);
                }
            });
        });
    }
    let stack = widget(
        Stack::column(0.0)
            .hittable()
            .width(LengthSpec::Fill)
            .padding_step(inset::step::CHIP_X, inset::step::TIGHT)
            .radius(nana_ui_core::RadiusTier::Sm)
            .with_layout(|l| {
                l.border_width = Some(crate::ui::kit::HAIRLINE);
                l.border_style = Some(nana_ui_core::BorderStyle::Solid);
            }),
    )
    .key(match source {
        RowSource::Chat(seq) => format!("chat-row:{seq}"),
        RowSource::History(id) => format!("chat-row:h{id}"),
    });
    let stack = if let Some(nr) = row_ref {
        stack.node_ref(nr)
    } else {
        stack
    };
    stack
    .on(move |e: &PointerHoverChanged| hovered.set(e.hovered))
    .on(move |e: &FocusWithinChanged| focused.set(e.focused))
    .bind(move |s: &mut Stack| {
        let interactive = matches!(source, RowSource::Chat(_));
        let selected = matches!(source, RowSource::Chat(seq) if ui.chat_target.get() == Some(seq));
        let active = interactive && (selected || hovered.get() || focused.get());
        let mut accent = palette(ui.chrome()).accent.as_rgba_array();
        let border = if active { accent } else { [0.0; 4] };
        accent[3] = if selected {
            crate::ui::kit::wash::SELECTED
        } else if active {
            crate::ui::kit::wash::HOVER
        } else {
            0.0
        };
        let l = s.layout_mut();
        l.paint_colors.background = Some(nana_ui_core::PaintColor::srgb(if !active {
            paid.map_or(accent, |mut p| {
                p[3] = PAID_WASH;
                p
            })
        } else {
            accent
        }));
        l.paint_colors.border = Some(nana_ui_core::PaintColor::srgb(border));
    })
    .children(content)
    .into_any()
}

/// Stable action slots: opacity hides paint without removing keyboard targets.
/// Pointer hit testing is disabled until the row is hovered or focus enters it.
pub(super) fn actions_width(ui: Ui) -> f32 {
    action_widths(ui).into_iter().sum::<f32>() + gap::TIGHT
}

fn action_widths(ui: Ui) -> [f32; 2] {
    match ui.locale.get_untracked() {
        nanatype_i18n::Locale::ZhCn | nanatype_i18n::Locale::ZhTw => [54.0, 54.0],
        nanatype_i18n::Locale::EnUs => [64.0, 80.0],
        nanatype_i18n::Locale::JaJp => [54.0, 90.0],
    }
}

fn row_actions(
    ui: Ui,
    seq: u64,
    style: ChatPanelStyle,
    hovered: Signal<bool>,
    focused: Signal<bool>,
) -> AnyView {
    let height = if style == ChatPanelStyle::Compact {
        COMPACT_ACTION_H
    } else {
        HISTORY_ACTION_H
    };
    let width = actions_width(ui);
    let button = move |reply: bool| {
        let mut b = Button::new(ui.now_t(if reply { "chat-reply" } else { "chat-at-short" }))
            .accessible_name(ui.now_t(if reply {
                "chat-reply"
            } else {
                "chat-at-action"
            }))
            .icon(if reply { ti::ARROW_BACK_UP } else { ti::AT })
            .icon_size(crate::ui::kit::icon::SM)
            .icon_gap(gap::HAIR);
        let layout = Arc::make_mut(&mut b.style.layout);
        layout.width = Some(LengthSpec::Px(action_widths(ui)[usize::from(!reply)]));
        layout.height = Some(LengthSpec::Px(height));
        layout.min_height = Some(LengthSpec::Px(height));
        layout.font_size = Some(Type::Micro.size());
        layout.line_height = Some(nana_ui_core::LineHeightSpec::Relative(1.25));
        layout.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        layout.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
        layout.flex_shrink = Some(0.0);
        let layout = b.style.layout.clone();
        b = b.layout(layout);
        let (foreground, background, hover, pressed) = if reply {
            (
                SemanticColorRole::AccentOnSoft,
                SemanticColorRole::AccentSoft,
                SemanticColorRole::AccentSoftHover,
                SemanticColorRole::AccentSoftPressed,
            )
        } else {
            (
                SemanticColorRole::HighlightText,
                SemanticColorRole::Highlight,
                SemanticColorRole::HighlightHover,
                SemanticColorRole::HighlightPressed,
            )
        };
        let mut st = std::mem::take(&mut b.style);
        // A pill at these heights.
        st.radius = Some(nana_ui_core::RadiusTier::Full);
        st.foreground = Some(foreground);
        st.background = Some(background);
        st.interaction.hovered.background = Some(hover);
        st.interaction.pressed.background = Some(pressed);
        b = b.style(st);
        widget(b)
            .bind(move |b: &mut Button| {
                let show = hovered.get() || focused.get() || ui.chat_target.get() == Some(seq);
                let l = Arc::make_mut(&mut b.style.layout);
                l.opacity = Some(if show { 1.0 } else { 0.0 });
                l.pointer_events = Some(if show {
                    PointerEventsSpec::Auto
                } else {
                    PointerEventsSpec::None
                });
            })
            .on_cx(move |_, _: &Activate, cx| {
                super::motion::press(cx, ui.reduced_motion.get_untracked());
                cx.dispatch_program_all(Msg::Chat(ChatMsg::Mention { seq, reply }));
            })
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Px(width))
            .height(LengthSpec::Px(height))
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((button(true), button(false)))
    .into_any()
}

/// A small avatar and a single header above full-width, freely wrapping text.
/// Controls occupy only the header, leaving the body available for reading.
fn compact_message(ui: Ui, source: RowSource, width: f32, actions: Option<AnyView>) -> AnyView {
    let Some(row) = compact_meta(ui, source) else {
        return widget(Stack::row(0.0)).into_any();
    };
    let host = matches!(source, RowSource::History(_));
    // List and row padding, scrollbar, 24px avatar and its 8px gap.
    let col_w = (width - 74.0).max(100.0);
    let show_time = width >= 360.0;
    let name_w = (col_w
        - if actions.is_some() {
            actions_width(ui)
        } else {
            0.0
        }
        - if show_time { 42.0 } else { 0.0 }
        - if host { 32.0 } else { 0.0 }
        - 8.0)
        .max(24.0);
    let mut name_style = Type::Strong.style();
    name_style.foreground = Some(if host {
        SemanticColorRole::Accent
    } else {
        SemanticColorRole::Text
    });
    Arc::make_mut(&mut name_style.layout).max_width = Some(LengthSpec::Px(name_w));
    let header = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_height = Some(LengthSpec::Px(META_LINE_H))),
    )
    .children((
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(name_w))
                .with_layout(|l| {
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.overflow_x = OverflowSpec::Hidden;
                    l.flex_shrink = Some(1.0);
                }),
        )
        .children(widget(
            Text::new(row.author.clone()).style(name_style).truncating(),
        )),
        host.then(|| {
            widget(
                Text::new(ui.now_t("history-role-host"))
                    .style({
                        let mut st = Type::Micro.style();
                        let l = Arc::make_mut(&mut st.layout);
                        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
                        l.flex_shrink = Some(0.0);
                        st
                    })
                    .color(SemanticColorRole::Muted),
            )
        }),
        widget(Stack::spacer()),
        show_time.then(|| {
            widget(
                Text::new(history::local_hm(row.at))
                    .style({
                        let mut st = Type::Micro.style();
                        let l = Arc::make_mut(&mut st.layout);
                        l.white_space = nana_ui_core::WhiteSpaceSpec::Nowrap;
                        l.flex_shrink = Some(0.0);
                        crate::ui::tnum(l);
                        st
                    })
                    .color(SemanticColorRole::Faint),
            )
        }),
        actions,
    ));
    let metadata = row.metadata.map(|label| {
        widget(
            Text::new(label)
                .style(Type::Micro.style())
                .color(SemanticColorRole::Muted)
                .truncating(),
        )
    });
    let quote = row.reply.as_ref().map(|(name, text)| {
        let mut st = Type::Micro.style();
        Arc::make_mut(&mut st.layout).max_width = Some(LengthSpec::Px(col_w));
        widget(
            Text::new(format!("↪ {name}：{}", text.replace(['\r', '\n'], " ")))
                .style(st)
                .color(SemanticColorRole::Muted)
                .truncating(),
        )
    });
    let chrome = ui.chrome_untracked();
    let colors = palette(chrome);
    let look = Look {
        size: Type::Chat.size(),
        color: rgba8(colors.text),
        weight: Type::Chat.weight(),
        line_height: 1.35,
        sticker_scale: 1.0,
        body: None,
        name: None,
        accent: None,
        latin: None,
        mention: MentionLook::for_ui(chrome),
        ink: None,
    };
    let mut body_style = Type::Chat.style();
    body_style.foreground = Some(SemanticColorRole::Text);
    Arc::make_mut(&mut body_style.layout).line_height =
        Some(nana_ui_core::LineHeightSpec::Relative(1.35));
    let body = widget(
        RichTextView::new("")
            .style(body_style)
            .width(LengthSpec::Fill),
    )
    .bind(move |v: &mut RichTextView| {
        // Read only the matching stream; image completion updates this node in place.
        match source {
            RowSource::Chat(_) => {
                ui.chat.get();
            }
            RowSource::History(_) => {
                ui.history.get();
            }
        }
        let look = Look {
            sticker_scale: ui.settings.with(|s| s.assets.sticker_scale),
            ..look.clone()
        };
        let Some(rich) = source.with_doc(ui, |doc| {
            to_rich(
                doc,
                &Env {
                    look: &look,
                    urls: &ui.asset_urls.get(),
                    editor: false,
                    locale: ui.locale.get(),
                },
            )
        }) else {
            return;
        };
        if v.value != rich {
            v.value = rich;
        }
    });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Start)
            .width(LengthSpec::Fill),
    )
    .children((
        asset_avatar(
            *ui,
            row.avatar.clone(),
            &row.author,
            AVATAR,
            colors.accent.as_rgba_array(),
        ),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::HAIR)
                .width(LengthSpec::Px(col_w))
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((header, metadata, quote, body)),
    ))
    .into_any()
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
        history: &[nanatype_core::HistoryRow],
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
    let links = ui.chat_source.with(|cs| {
        [
            cs.get(crate::ui::BliveFeedKind::Blivechat).link,
            cs.get(crate::ui::BliveFeedKind::Laplace).link,
            cs.get(crate::ui::BliveFeedKind::Comet).link,
            super::twitch::link(&ui.twitch.get().connection),
        ]
    });
    combined_link(&links).tone()
}

/// Connection status dot + truncating status text for the Input window titlebar.
/// Non-interactive so pointer drags pass straight through to the draggable titlebar.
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
                super::twitch::connection(ui)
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
        ui.chat_source.with(|cs| {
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
    let target = ui.chat_target.get_untracked();
    if *last == target {
        return;
    }
    *last = target;
    let Some(scroll_id) = ui.chat_scroll.get_untracked() else {
        return;
    };
    let scroll = nana_ui::runtime::Entity::<ScrollView>::from_stable_id(scroll_id);
    let Some(seq) = target else {
        let _ = doc.context_mut().set_scroll_follow_end(scroll, true);
        return;
    };
    let _ = doc.context_mut().set_scroll_follow_end(scroll, false);
    let row_id = ui.chat_row_nodes.with_untracked(|map| {
        map.lock()
            .ok()
            .and_then(|g| g.get(&seq).and_then(|(_, nr)| nr.get_untracked()))
    });
    if let Some(row_id) = row_id {
        let _ = doc.context_mut().scroll_into_view(scroll, row_id, 8.0);
        return;
    }
    let idx = ui.chat_feed_seqs.with_untracked(|seqs| {
        seqs.iter()
            .position(|entry| *entry == Some(seq))
    });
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
    let initial_open = ui.input_chat_open.get_untracked();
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
            let open = ui.input_chat_open.get();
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
            let label: Arc<str> = super::I18N.t_in(ui.locale.get(), key).into();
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
    let face = widget(btn)
        .key("input-chat-filter")
        .bind(move |b: &mut IconButton| {
            let on = crate::ui::effective_input_popup(ui) == crate::ui::InputPopupPanel::ChatFilter;
            if b.selected != on {
                b.selected = on;
            }
            let tip = if on { None } else { tooltip.clone() };
            if b.tooltip != tip {
                b.tooltip = tip;
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            crate::ui::InputPopupPanel::ChatFilter.toggle(ui, cx);
        })
        .into_any();
    super::input::popup::single_popover(
        ui,
        crate::ui::InputPopupPanel::ChatFilter,
        label,
        PopoverPlacement::Bottom,
        nana_ui::runtime::PopoverAlignment::Start,
        face,
    )
}

/// What the list lets through and how it looks, behind the titlebar's filter popover.
pub(super) fn filters_body(ui: Ui) -> AnyView {
    let settings_btn = widget(
        IconButton::new(ti::SETTINGS, ui.now_t("window-settings"))
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("window-settings")),
    )
    .on_cx(move |_, _: &Activate, cx| {
        crate::ui::InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            page: super::settings::Page::DanmakuHistory,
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
            page: super::settings::Page::DanmakuHistory,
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
            super::settings::chat_panel_style(ui),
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
                    s.integrations.blivechat.room_kind
                        == nanatype_settings::BliveRoomKind::AuthCode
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
        move || (ui.locale.get(), ui.settings.with(|s| chat_configured(s))),
        move |(_, configured)| {
            if *configured {
                return crate::ui::empty_state::card(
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
                    page: super::settings::Page::DanmakuHistory,
                    subtab: 0,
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
        let filter = ui.settings.with(|s| s.integrations.chat.panel.clone());
        let chat = ui.chat.get();
        let history = ui.history.get();
        let out = feed.lock().unwrap().update(&chat, &history, &filter);
        let seqs: Vec<Option<u64>> = out
            .iter()
            .map(|r| match r {
                RowSource::Chat(seq) => Some(*seq),
                RowSource::History(_) => None,
            })
            .collect();
        ui.chat_feed_seqs.set(Arc::new(seqs));
        out
    });
    let follow = ui.chat_follow;
    let scroll = ui.chat_scroll;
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
                ui.chat_width.get().round() as i32,
                ui.chrome_dark.get(),
                ui.chrome_accent.get(),
                ui.chrome_contrast.get(),
                ui.locale.get(),
                ui.reduced_motion.get(),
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
                let pill_active = ui.playback_status.get() != nanatype_core::PlaybackStatus::Idle
                    || ui.queued.get() > 0;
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
        if (ui.chat_width.get_untracked() - e.width).abs() >= 4.0 {
            ui.chat_width.set(e.width);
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
    use nanatype_blive::chat::Guard;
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
        let history = vec![nanatype_core::HistoryRow {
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
        }];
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
        changed[0].reveal = Some(nanatype_core::Reveal::full(5));
        assert_eq!(feed.update(&chat, &changed, &ChatFilter::default()), all);
        // Clearing the viewer buffer cannot re-add a row from the captured history.
        let mut external = changed[0].clone();
        external.key = 3;
        external.item.kind = SourceKind::Chat;
        changed.push(external);
        assert_eq!(
            feed.update(&[], &changed, &ChatFilter::default()),
            [RowSource::History(1)]
        );
    }
}
