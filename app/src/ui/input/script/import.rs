use super::super::*;
use super::{NUMBER_W, edit_form, form_open, grow_shrink, label, msg};
use crate::msg::ScriptMsg;
use SemanticColorRole as Color;
use nana_ui::runtime::view::{Computed, computed, node_ref, on_mount};
use nana_ui::runtime::{Switch, ToggleChanged};
use nanatype_core::script::{LONG_LINE_CHARS, Piece, SplitRules, split};

const PREVIEW_MAX: usize = 200;
const SIDE_BY_SIDE: f32 = 660.0;
/// Least height of a split rule's label beside its switch.
const RULE_TEXT_MIN_H: f32 = 36.0;
/// Padding of the rule switch row, across and down.
const RULE_PAD: (f32, f32) = (14.0, 1.0);
/// Padding of one previewed line, across and down.
const LINE_PAD: (f32, f32) = (5.0, 8.0);
/// Height of a page tab.
const TAB_H: f32 = 32.0;
/// Thickness of the line under a page tab.
const TAB_UNDERLINE_H: f32 = 2.0;
/// Height of the tab strip and of the preview's heading row.
const HEADER_H: f32 = 34.0;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Source,
    Rules,
    Preview,
}

#[derive(Default, PartialEq)]
struct Preview {
    count: usize,
    long: usize,
    rows: Vec<Piece>,
}

#[derive(Clone, Copy)]
struct Import {
    ui: Ui,
    page: Signal<Page>,
    wide: Computed<bool>,
    preview: Computed<Arc<Preview>>,
    previous: Signal<Option<Arc<Preview>>>,
}

fn flexible(l: &mut nana_ui_core::LayoutStyle) {
    grow_shrink(l);
    l.min_height = Some(LengthSpec::Px(0.0));
}

fn column() -> Stack {
    Stack::fill_column(0.0).with_layout(flexible)
}

fn scroll() -> ScrollView {
    ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        flexible(l);
        l.width = Some(LengthSpec::Fill);
        l.height = Some(LengthSpec::Px(0.0));
    })
}

fn fill_label(text: String, kind: Type, color: Color) -> AnyView {
    widget(Stack::row(0.0).with_layout(|l| {
        grow_shrink(l);
        l.overflow_x = OverflowSpec::Hidden;
        l.width = Some(LengthSpec::Px(0.0));
    }))
    .children(widget(
        Text::new(text)
            .style(kind.style())
            .color(color)
            .truncating(),
    ))
    .into_any()
}

fn rule(
    ctx: Import,
    key: &'static str,
    hint: String,
    get: fn(&SplitRules) -> bool,
    set: fn(&mut SplitRules, bool),
) -> AnyView {
    let ui = ctx.ui;
    let checked = move || {
        ui.input
            .script_form
            .with(|f| f.as_ref().is_some_and(|f| get(&f.rules)))
    };
    let toggle = move |value| {
        ctx.previous.set(ctx.wide.get().then(|| ctx.preview.get()));
        edit_form(ui, |f| set(&mut f.rules, value));
    };
    let name = ui.now_t(key);
    let switch = widget(
        kit::compact_switch(checked())
            .accessible_name(name.clone())
            .accessible_description(hint.clone()),
    )
    .key(format!("input-script-rule-{key}"))
    .bind(move |s: &mut Switch| s.checked = checked())
    .on(move |e: &ToggleChanged| toggle(e.checked));
    let mut style = NodeStyle::default();
    let l = Arc::make_mut(&mut style.layout);
    grow_shrink(l);
    l.width = Some(LengthSpec::Px(0.0));
    l.min_height = Some(LengthSpec::Px(RULE_TEXT_MIN_H));
    l.padding_right = Some(LengthSpec::Px(gap::CONTROL));
    let text = widget(
        Button::new("")
            .accessible_name(name.clone())
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .style(style),
    )
    .key(format!("input-script-row-{key}"))
    .on(move |_: &Activate| toggle(!checked()))
    .children(
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Fill)
                .align(AlignSpec::Center)
                .gap_step(gap::step::TIGHT)
                .wrap(true),
        )
        .children((
            widget(Stack::row(0.0).with_layout(grow_shrink))
                .children(widget(Type::Body.text(name))),
            dynamic(checked, move |on| {
                label(
                    hint.clone(),
                    Type::Caption,
                    if *on { Color::Accent } else { Color::Muted },
                )
            }),
        )),
    );
    widget(
        Stack::row(0.0)
            .padding_xy(RULE_PAD.0, RULE_PAD.1)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center),
    )
    .children((text, switch))
    .into_any()
}

fn rules(ctx: Import) -> AnyView {
    let ui = ctx.ui;
    let group = || {
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Fill)
                .surface(Color::Surface)
                .radius(nana_ui_core::RadiusTier::Md),
        )
    };
    widget(scroll())
        .key("input-script-rules")
        .children(
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .gap_step(gap::step::CONTROL),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .width(LengthSpec::Fill)
                        .align(AlignSpec::Center),
                )
                .children((
                    fill_label(ui.now_t("script-punctuation"), Type::Small, Color::Muted),
                    caption(ui.now_t("script-always")),
                )),
                group().children((
                    rule(
                        ctx,
                        "script-rule-question",
                        "？ ！".into(),
                        |r| r.question,
                        |r, v| r.question = v,
                    ),
                    rule(
                        ctx,
                        "script-rule-ellipsis",
                        "……   ...".into(),
                        |r| r.ellipsis,
                        |r, v| r.ellipsis = v,
                    ),
                    rule(
                        ctx,
                        "script-rule-latin",
                        ".   ?   !".into(),
                        |r| r.latin,
                        |r, v| r.latin = v,
                    ),
                )),
                caption(ui.now_t("script-breaks")),
                group().children((
                    rule(
                        ctx,
                        "script-rule-blank-line",
                        ui.now_t("script-rule-blank-hint"),
                        |r| r.blank_line,
                        |r, v| r.blank_line = v,
                    ),
                    rule(
                        ctx,
                        "script-rule-line-break",
                        ui.now_t("script-rule-line-hint"),
                        |r| r.line_break,
                        |r, v| r.line_break = v,
                    ),
                )),
                group().children(rule(
                    ctx,
                    "script-rule-long",
                    ui.tr(
                        "script-rule-long-hint",
                        &[("chars", LONG_LINE_CHARS.into())],
                    ),
                    |r| r.long_at_comma.is_some(),
                    |r, v| r.long_at_comma = v.then_some(LONG_LINE_CHARS),
                )),
            )),
        )
        .into_any()
}

fn form_fields(ctx: Import) -> AnyView {
    let ui = ctx.ui;
    let form = ui.input.script_form.get_untracked().unwrap_or_default();
    let title = widget(
        crate::ui::kit::text_input(form.title.clone())
            .placeholder(ui.now_t("script-title-placeholder"))
            .label(ui.now_t("script-title-placeholder"))
            .size(ControlSize::Small),
    )
    .key("input-script-title")
    .on(move |e: &TextChanged| {
        let value = e.value.to_string();
        edit_form(ui, |f| f.title = value);
    });
    let source = widget(
        crate::ui::kit::text_area(form.source.clone())
            .placeholder(ui.now_t("script-source-placeholder"))
            .label(ui.now_t("script-source")),
    )
    .key("input-script-source")
    .bind(|a: &mut TextArea| {
        let l = Arc::make_mut(&mut a.style.layout);
        l.width = Some(LengthSpec::Fill);
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    })
    .on(move |e: &TextChanged| {
        let value = e.value.to_string();
        ctx.previous.set(None);
        edit_form(ui, |f| f.source = value);
    });

    widget(column().gap_step(gap::step::CONTROL))
        .children((title, source))
        .into_any()
}

// Keep the fading layer inside its row so it follows scrolling and clipping.
fn change_highlight() -> AnyView {
    let layer = node_ref();
    on_mount(move |cx| {
        let Some(id) = layer.get_untracked() else {
            return;
        };
        let mut mutations = nana_ui::runtime::MutationQueue::new();
        mutations
            .node(id, cx.animation_now())
            .transition()
            .opacity(0.0)
            .duration(cx.motion_duration(std::time::Duration::from_millis(950)))
            .start();
        let _ = cx.commit_mutations(mutations);
    });
    widget(
        Stack::row(0.0)
            .surface(Color::AccentSoft)
            .radius(nana_ui_core::RadiusTier::Sm)
            .with_layout(|l| {
                l.position = PositionSpec::Absolute;
                l.offset_left = Some(LengthSpec::Px(0.0));
                l.offset_top = Some(LengthSpec::Px(0.0));
                l.width = Some(LengthSpec::Percent(100.0));
                l.height = Some(LengthSpec::Percent(100.0));
                l.pointer_events = Some(PointerEventsSpec::None);
            }),
    )
    .node_ref(layer)
    .into_any()
}

// Match unchanged sentences even when a new split moves every subsequent index.
fn preview(ctx: Import) -> AnyView {
    let ui = ctx.ui;
    let list =
        dynamic(
            move || (ctx.preview.get(), ctx.previous.get()),
            move |(data, previous)| {
                if data.count == 0 {
                    return caption(ui.now_t("script-preview-empty")).into_any();
                }
                let mut rows = Vec::new();
                if data.long > 0 {
                    rows.push(label(
                        ui.tr(
                            "script-preview-long",
                            &[
                                ("count", data.long.into()),
                                ("chars", LONG_LINE_CHARS.into()),
                            ],
                        ),
                        Type::Caption,
                        Color::Warning,
                    ));
                }
                let old: std::collections::HashSet<_> = previous
                    .iter()
                    .flat_map(|p| p.rows.iter().map(|r| (&r.markup, r.paragraph)))
                    .collect();
                for (i, piece) in data.rows.iter().enumerate() {
                    let changed =
                        previous.is_some() && !old.contains(&(&piece.markup, piece.paragraph));
                    let text = nanatype_markup::parse(&piece.markup)
                        .doc
                        .plain_text()
                        .replace(['\r', '\n'], " ");
                    let mut body = Type::Body.style();
                    kit::wrap_anywhere(&mut body);
                    if piece.chars > usize::from(LONG_LINE_CHARS) {
                        body.set_foreground(Some(Color::Warning))
                    }
                    let flash = changed.then(change_highlight);
                    rows.push(
                        widget(
                            Stack::row(0.0)
                                .padding_xy(LINE_PAD.0, LINE_PAD.1)
                                .width(LengthSpec::Fill)
                                .align(AlignSpec::Start)
                                .with_layout(|l| {
                                    l.position = PositionSpec::Relative;
                                    if piece.paragraph {
                                        l.margin_top = Some(LengthSpec::Px(gap::CONTROL))
                                    }
                                }),
                        )
                        .key(format!("input-script-preview-{i}"))
                        .children((
                            flash,
                            widget(Stack::row(0.0).width(LengthSpec::Px(NUMBER_W))).children(
                                label(format!("{:02}", i + 1), Type::Small, Color::Muted),
                            ),
                            widget(Stack::row(0.0).with_layout(grow_shrink))
                                .children(widget(Text::new(text).style(body))),
                        ))
                        .into_any(),
                    );
                }
                if data.count > PREVIEW_MAX {
                    rows.push(
                        caption(ui.tr(
                            "script-preview-more",
                            &[("count", (data.count - PREVIEW_MAX).into())],
                        ))
                        .into_any(),
                    );
                }
                widget(Stack::column(0.0).width(LengthSpec::Fill))
                    .children(rows)
                    .into_any()
            },
        );
    widget(scroll())
        .key("input-script-preview")
        .children(list)
        .into_any()
}

fn tab(ctx: Import, page: Page, key: &'static str, title: String) -> AnyView {
    let active = move || {
        ctx.page.get() == page
            || (ctx.wide.get() && page == Page::Source && ctx.page.get() == Page::Preview)
    };
    let mut style = NodeStyle::default();
    let l = Arc::make_mut(&mut style.layout);
    l.height = Some(LengthSpec::Px(TAB_H));
    l.width = Some(LengthSpec::Fill);
    l.min_width = Some(LengthSpec::Px(0.0));
    widget(
        Stack::fill_column(0.0)
            .width(LengthSpec::Px(0.0))
            .with_layout(grow_shrink),
    )
    .children((
        widget(
            Button::new(title)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .style(style),
        )
        .key(key)
        .on(move |_: &Activate| ctx.page.set(page)),
        dynamic(active, |active| {
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Fill)
                    .height(LengthSpec::Px(TAB_UNDERLINE_H))
                    .surface(if *active {
                        Color::Accent
                    } else {
                        Color::Border
                    }),
            )
        }),
    ))
    .into_any()
}

fn footer(ctx: Import) -> AnyView {
    let ui = ctx.ui;
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center)
            .gap_step(gap::step::TIGHT)
            .padding_step(inset::step::PANEL, inset::step::BAR_Y)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .key("input-script-footer")
    .children((
        fill_label(
            ui.now_t("script-stored-locally"),
            Type::Caption,
            Color::Muted,
        ),
        widget(
            Button::new(ui.now_t("script-cancel"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-script-cancel")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(msg(ScriptMsg::CancelImport))),
        widget(
            Button::new(ui.now_t("script-start"))
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small),
        )
        .key("input-script-start")
        .bind(move |b: &mut Button| b.disabled = ctx.preview.with(|p| p.count == 0))
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(msg(ScriptMsg::Start))),
    ))
    .into_any()
}

fn import_body(ctx: Import) -> AnyView {
    let ui = ctx.ui;
    let wide = move || ctx.wide.get();
    let pane = || {
        Stack::fill_column(0.0)
            .width(LengthSpec::Px(0.0))
            .gap_step(gap::step::CONTROL)
            .with_layout(flexible)
    };
    let count = move || ctx.preview.with(|p| p.count);
    let count_text = move |n: usize| ui.tr("script-preview-count", &[("count", n.into())]);
    let tabs = widget(
        Stack::row(0.0)
            .height(LengthSpec::Px(HEADER_H))
            .width(LengthSpec::Fill)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        tab(
            ctx,
            Page::Source,
            "input-script-tab-source",
            ui.now_t("script-source"),
        ),
        tab(
            ctx,
            Page::Rules,
            "input-script-tab-rules",
            ui.now_t("script-rules"),
        ),
        dynamic(
            move || (wide(), count()),
            move |(wide, n)| {
                (!wide).then(|| {
                    tab(
                        ctx,
                        Page::Preview,
                        "input-script-tab-preview",
                        ui.tr("script-preview-tab", &[("count", (*n).into())]),
                    )
                })
            },
        ),
    ));
    let workspace = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .gap_step(gap::step::GROUP)
            .with_layout(|l| {
                flexible(l);
                l.height = Some(LengthSpec::Px(0.0));
                l.align_items = AlignSpec::Stretch;
            }),
    )
    .children((
        widget(pane()).children((
            tabs,
            widget(column())
                .visible(move || {
                    ctx.page.get() != Page::Rules && (wide() || ctx.page.get() != Page::Preview)
                })
                .children(form_fields(ctx)),
            widget(column())
                .visible(move || ctx.page.get() == Page::Rules)
                .children(rules(ctx)),
            widget(column())
                .visible(move || !wide() && ctx.page.get() == Page::Preview)
                .children(dynamic(
                    move || !wide() && ctx.page.get() == Page::Preview,
                    move |show| show.then(|| preview(ctx)),
                )),
        )),
        widget(pane())
            .visible(wide)
            .children(dynamic(wide, move |show| {
                show.then(|| {
                    widget(column().gap_step(gap::step::CONTROL)).children((
                        widget(
                            Stack::row(0.0)
                                .height(LengthSpec::Px(HEADER_H))
                                .width(LengthSpec::Fill)
                                .align(AlignSpec::Center),
                        )
                        .children((
                            fill_label(ui.now_t("script-preview"), Type::Strong, Color::Text),
                            dynamic(count, move |n| {
                                label(count_text(*n), Type::Small, Color::Accent)
                            }),
                        )),
                        preview(ctx),
                    ))
                })
            })),
    ));
    widget(column())
        .children((
            widget(
                column()
                    .padding_step(inset::step::PANEL, inset::step::PANEL)
                    .gap_step(gap::step::CONTROL),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .width(LengthSpec::Fill)
                        .align(AlignSpec::Center)
                        .with_layout(|l| l.flex_shrink = Some(0.0)),
                )
                .children((
                    fill_label(ui.now_t("script-import-title"), Type::Title, Color::Text),
                    kit::button(ui.now_t("script-open-file"), || msg(ScriptMsg::PickFile)),
                )),
                workspace,
            )),
            kit::rule(),
            footer(ctx),
        ))
        .into_any()
}

pub(super) fn import_pane_for(ui: Ui, width: Signal<f32>) -> AnyView {
    let wide = computed(move || width.get() >= SIDE_BY_SIDE);
    let preview = computed(move || {
        ui.input.script_form.with(|f| {
            let Some(f) = f else {
                return Arc::new(Preview::default());
            };
            let mut rows = split(&f.source, &f.rules);
            let count = rows.len();
            let long = rows
                .iter()
                .filter(|p| p.chars > usize::from(LONG_LINE_CHARS))
                .count();
            rows.truncate(PREVIEW_MAX);
            rows.shrink_to_fit();
            Arc::new(Preview { count, long, rows })
        })
    });
    widget(column().surface(Color::Background))
        .key("script-window-import")
        .visible(move || form_open(ui))
        .children(dynamic(
            move || {
                (
                    ui.chrome.locale.get(),
                    ui.input
                        .script_form
                        .with(|f| f.as_ref().map(|f| f.revision)),
                )
            },
            move |(_, revision)| {
                revision.map(|_| {
                    import_body(Import {
                        ui,
                        wide,
                        preview,
                        page: signal(Page::Source),
                        previous: signal(None),
                    })
                })
            },
        ))
        .into_any()
}
