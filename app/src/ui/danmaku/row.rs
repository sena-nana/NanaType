use super::*;
use crate::chat::ChatMessageUiExt as _;
use crate::ui::motion;
const META_LINE_H: f32 = 22.0;
const COMPACT_ACTION_H: f32 = 22.0;
const HISTORY_ACTION_H: f32 = 26.0;
const AVATAR: f32 = 24.0;
const HISTORY_PAD_X: f32 = inset::PANEL;
const PAID_WASH: f32 = 0.18;

#[derive(Clone)]
enum RowDoc {
    Chat {
        msg: Arc<crate::chat::ChatMessage>,
        locale: crate::i18n::Locale,
    },
    History(Arc<nanatype_core::HistoryRow>),
}

impl PartialEq for RowDoc {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Chat { msg: a, locale: la }, Self::Chat { msg: b, locale: lb }) => {
                Arc::ptr_eq(a, b) && la == lb
            }
            (Self::History(a), Self::History(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl RowDoc {
    fn with_doc<R>(&self, f: impl FnOnce(&nanatype_model::Document) -> R) -> R {
        match self {
            Self::Chat { msg, locale } => {
                if matches!(msg.kind, crate::chat::ChatKind::Text) {
                    f(&msg.doc)
                } else {
                    let doc = msg.display_doc(*locale);
                    f(&doc)
                }
            }
            Self::History(row) => f(row.doc()),
        }
    }
}

fn doc_has_media(doc: &nanatype_model::Document) -> bool {
    doc.paragraphs.iter().any(|p| {
        p.inlines
            .iter()
            .any(|inline| matches!(inline, nanatype_model::Inline::Atom(_)))
    })
}

/// Disjoint identities keep live chat and local lines from colliding in this feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum RowSource {
    Chat(u64),
    History(u64),
}
impl RowSource {
    fn chat_at(ui: Ui, seq: u64) -> Option<usize> {
        ui.chat.index.with(|index| index.get(&seq).copied())
    }

    fn history_at(ui: Ui, key: u64) -> Option<usize> {
        ui.history.index.with(|index| index.get(&key).copied())
    }

    fn snapshot(self, ui: Ui) -> Option<RowDoc> {
        match self {
            Self::History(key) => {
                let at = Self::history_at(ui, key)?;
                ui.history
                    .rows
                    .with(|rows| rows.get(at).cloned())
                    .map(RowDoc::History)
            }
            Self::Chat(seq) => {
                let at = Self::chat_at(ui, seq)?;
                let locale = ui.chrome.locale.get();
                ui.chat
                    .messages
                    .with(|rows| rows.get(at).cloned())
                    .map(|msg| RowDoc::Chat { msg, locale })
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
            ui.history.rows_raw.with_untracked(|rows| {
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
            ui.chat.messages.with_untracked(|rows| {
                rows.get(at).map(|m| {
                    let mut labels = vec![ui.now_t(m.platform.label_key())];
                    if m.owner {
                        labels.push(ui.now_t("chat-room-owner"));
                    } else if m.admin {
                        labels.push(ui.now_t("chat-moderator"));
                    }
                    if m.guard != nanatype_chat::blive::chat::Guard::None {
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

pub use crate::ui::avatar::{asset_avatar, reactive_picture};

pub(super) fn action(
    ui: Ui,
    icon: nana_ui::runtime::Icon,
    key: &str,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    crate::ui::kit::icon_action(icon, ui.now_t(key), true, msg)
}

pub(super) fn row_view(ui: Ui, source: RowSource, width: f32) -> AnyView {
    let hovered = signal(false);
    let focused = signal(false);
    let paid = match source {
        RowSource::Chat(seq) => RowSource::chat_at(ui, seq).and_then(|at| {
            ui.chat
                .messages
                .with_untracked(|rows| rows.get(at).and_then(|m| crate::chat::paid_color(&m.kind)))
        }),
        RowSource::History(_) => None,
    };
    let content = dynamic(
        move || ui.chrome.settings.with(|s| s.integrations.chat.panel_style),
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
        static CHAT_ROW_TOKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let token = CHAT_ROW_TOKEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ui.chat.row_nodes.with_untracked(|map| {
            if let Ok(mut guard) = map.lock() {
                guard.insert(seq, (token, nr));
            }
        });
        nana_ui::runtime::view::on_cleanup(move || {
            ui.chat.row_nodes.with_untracked(|map| {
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
            let selected =
                matches!(source, RowSource::Chat(seq) if ui.chat.target.get() == Some(seq));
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
    match ui.chrome.locale.get_untracked() {
        crate::i18n::Locale::ZhCn | crate::i18n::Locale::ZhTw => [54.0, 54.0],
        crate::i18n::Locale::EnUs => [64.0, 80.0],
        crate::i18n::Locale::JaJp => [54.0, 90.0],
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
        st.set_radius(Some(nana_ui_core::RadiusTier::Full));
        st.set_foreground(Some(foreground));
        st.set_background(Some(background));
        st.interaction.hovered.background = Some(hover);
        st.interaction.pressed.background = Some(pressed);
        b = b.style(st);
        widget(b)
            .bind(move |b: &mut Button| {
                let show = hovered.get() || focused.get() || ui.chat.target.get() == Some(seq);
                let l = Arc::make_mut(&mut b.style.layout);
                l.opacity = Some(if show { 1.0 } else { 0.0 });
                l.pointer_events = Some(if show {
                    PointerEventsSpec::Auto
                } else {
                    PointerEventsSpec::None
                });
            })
            .on_cx(move |_, _: &Activate, cx| {
                motion::press(cx, ui.chrome.reduced_motion.get_untracked());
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
    name_style.set_foreground(Some(if host {
        SemanticColorRole::Accent
    } else {
        SemanticColorRole::Text
    }));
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
    body_style.set_foreground(Some(SemanticColorRole::Text));
    Arc::make_mut(&mut body_style.layout).line_height =
        Some(nana_ui_core::LineHeightSpec::Relative(1.35));
    let row_doc = nana_ui::runtime::view::computed(move || source.snapshot(ui));
    let body = widget(
        RichTextView::new("")
            .style(body_style)
            .width(LengthSpec::Fill),
    )
    .bind(move |v: &mut RichTextView| {
        // Read only this row's memoized snapshot (`Arc::ptr_eq`), preventing
        // O(N) `to_rich` re-evaluation across unchanged rows when lists update.
        let Some(snapshot) = row_doc.get() else {
            return;
        };
        let look = Look {
            sticker_scale: ui.chrome.settings.with(|s| s.assets.sticker_scale),
            ..look.clone()
        };
        let rich = snapshot.with_doc(|doc| {
            let urls = if doc_has_media(doc) {
                ui.display.asset_urls.get()
            } else {
                Arc::default()
            };
            to_rich(
                doc,
                &Env {
                    look: &look,
                    urls: &urls,
                    editor: false,
                    locale: ui.chrome.locale.get(),
                },
            )
        });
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
