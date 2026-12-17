use super::super::*;
use super::{NUMBER_W, edit_form, form_open, grow_shrink, label, msg};
use crate::msg::ScriptMsg;
use nana_ui::runtime::{Checkbox, ToggleChanged};
use nanatype_core::script::{LONG_LINE_CHARS, SplitRules, split};

/// Lines the import preview lists; the count above it is always whole.
const PREVIEW_MAX: usize = 200;
/// Width below which the script import form stacks editor and preview vertically.
const IMPORT_STACK_BELOW: f32 = 520.0;
/// Minimum height of the script source editor when stacked vertically.
const SOURCE_MIN_H: f32 = 120.0;

/// One cutting rule as a checkbox.
fn rule_box(
    ui: Ui,
    key: &'static str,
    get: fn(&SplitRules) -> bool,
    set: fn(&mut SplitRules, bool),
) -> AnyView {
    widget(Checkbox::new(ui.now_t(key), false))
        .key(format!("input-script-rule-{key}"))
        .bind(move |c: &mut Checkbox| {
            let on = ui
                .input
                .script_form
                .with(|f| f.as_ref().is_some_and(|f| get(&f.rules)));
            if c.checked != on {
                c.checked = on;
            }
        })
        .on(move |e: &ToggleChanged| edit_form(ui, |f| set(&mut f.rules, e.checked)))
        .into_any()
}

/// What the form's text cuts into, as it would be read.
fn preview(ui: Ui) -> AnyView {
    let list = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.input
                    .script_form
                    .with(|f| f.as_ref().map(|f| (f.source.clone(), f.rules))),
            )
        },
        move |(_, form)| {
            let Some((source, rules)) = form else {
                return widget(Stack::row(0.0)).into_any();
            };
            let pieces = split(source, rules);
            if pieces.is_empty() {
                return label(
                    ui.now_t("script-preview-empty"),
                    Type::Caption,
                    SemanticColorRole::Muted,
                );
            }
            let long = pieces
                .iter()
                .filter(|p| p.chars > usize::from(LONG_LINE_CHARS))
                .count();
            let mut rows: Vec<AnyView> = vec![
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::CONTROL)
                        .align(AlignSpec::Center),
                )
                .children((
                    crate::ui::kit::badge(
                        ui.tr("script-preview-count", &[("count", pieces.len().into())]),
                        Tone::Neutral,
                    ),
                    (long > 0).then(|| {
                        crate::ui::kit::badge(
                            ui.tr(
                                "script-preview-long",
                                &[("count", long.into()), ("chars", LONG_LINE_CHARS.into())],
                            ),
                            Tone::Warning,
                        )
                    }),
                ))
                .into_any(),
            ];
            for (i, piece) in pieces.iter().enumerate().take(PREVIEW_MAX) {
                if piece.paragraph {
                    rows.push(
                        widget(Stack::row(0.0).height(LengthSpec::Px(gap::CONTROL))).into_any(),
                    );
                }
                let text = nanatype_markup::parse(&piece.markup)
                    .doc
                    .plain_text()
                    .replace(['\r', '\n'], " ");
                let long = piece.chars > usize::from(LONG_LINE_CHARS);
                let mut body = Type::Body.style();
                crate::ui::kit::wrap_anywhere(&mut body);
                if long {
                    body.foreground = Some(SemanticColorRole::Warning);
                }
                rows.push(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .width(LengthSpec::Fill)
                            .align(AlignSpec::Start),
                    )
                    .key(format!("input-script-preview-{i}"))
                    .children((
                        widget(
                            Text::new((i + 1).to_string())
                                .style(Type::Small.style())
                                .color(SemanticColorRole::Muted),
                        )
                        .bind(|t: &mut Text| {
                            let l = Arc::make_mut(&mut t.style.layout);
                            l.min_width = Some(LengthSpec::Px(NUMBER_W));
                            l.flex_shrink = Some(0.0);
                        }),
                        widget(Stack::row(0.0).with_layout(grow_shrink))
                            .children(widget(Text::new(text).style(body))),
                    ))
                    .into_any(),
                );
            }
            if pieces.len() > PREVIEW_MAX {
                rows.push(label(
                    ui.tr(
                        "script-preview-more",
                        &[("count", (pieces.len() - PREVIEW_MAX).into())],
                    ),
                    Type::Caption,
                    SemanticColorRole::Muted,
                ));
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(rows)
            .into_any()
        },
    );
    widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    }))
    .key("input-script-preview")
    .children(list)
    .into_any()
}

/// The form's fields, built again only when its text is replaced from a
/// file, so typing keeps the caret.
fn form_fields(ui: Ui) -> AnyView {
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
        l.min_height = Some(LengthSpec::Px(SOURCE_MIN_H));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    })
    .on(move |e: &TextChanged| {
        let value = e.value.to_string();
        edit_form(ui, |f| f.source = value);
    });
    let rules = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        caption(ui.now_t("script-rules")),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .wrap(true)
                .width(LengthSpec::Fill),
        )
        .children((
            rule_box(
                ui,
                "script-rule-question",
                |r| r.question,
                |r, v| r.question = v,
            ),
            rule_box(
                ui,
                "script-rule-ellipsis",
                |r| r.ellipsis,
                |r, v| r.ellipsis = v,
            ),
            rule_box(
                ui,
                "script-rule-blank-line",
                |r| r.blank_line,
                |r, v| r.blank_line = v,
            ),
            rule_box(
                ui,
                "script-rule-line-break",
                |r| r.line_break,
                |r, v| r.line_break = v,
            ),
            rule_box(ui, "script-rule-latin", |r| r.latin, |r, v| r.latin = v),
            rule_box(
                ui,
                "script-rule-long",
                |r| r.long_at_comma.is_some(),
                |r, v| r.long_at_comma = v.then_some(LONG_LINE_CHARS),
            ),
        )),
    ));
    widget(
        Stack::fill_column(0.0)
            .gap_step(gap::step::CONTROL)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
            }),
    )
    .children((title, source, rules))
    .into_any()
}

pub(super) fn import_pane_for(ui: Ui, width: Option<Signal<f32>>) -> AnyView {
    widget(
        Stack::fill_column(0.0)
            .gap_step(gap::step::GROUP)
            .padding_step(inset::step::PANEL, inset::step::PANEL)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
            }),
    )
    .key("script-window-import")
    .visible(move || form_open(ui))
    .children(dynamic(
        move || {
            let w = width.map_or_else(|| ui.input.width.get(), |s| s.get());
            (ui.chrome.locale.get(), w < IMPORT_STACK_BELOW)
        },
        move |(_, stacked)| import_body(ui, *stacked),
    ))
    .into_any()
}

fn import_body(ui: Ui, stacked: bool) -> AnyView {
    let fields = dynamic(
        move || {
            ui.input
                .script_form
                .with(|f| f.as_ref().map(|f| f.revision))
        },
        move |revision| match revision {
            Some(_) => form_fields(ui),
            None => widget(Stack::row(0.0)).into_any(),
        },
    );
    let start = widget(
        Button::new(ui.now_t("script-start"))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("input-script-start")
    .bind(move |b: &mut Button| {
        let empty = ui.input.script_form.with(|f| {
            f.as_ref()
                .is_none_or(|f| split(&f.source, &f.rules).is_empty())
        });
        if b.disabled != empty {
            b.disabled = empty;
        }
    })
    .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(msg(ScriptMsg::Start)));
    let column = |gap_step| {
        widget(
            Stack::fill_column(0.0)
                .gap_step(gap_step)
                .with_layout(move |l| {
                    if stacked {
                        l.width = Some(LengthSpec::Fill);
                        l.height = Some(LengthSpec::Px(0.0));
                    } else {
                        l.width = Some(LengthSpec::Px(0.0));
                    }
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.min_height = Some(LengthSpec::Px(0.0));
                }),
        )
    };
    let split_container = if stacked {
        Stack::column(0.0)
    } else {
        Stack::row(0.0)
    };
    widget(
        Stack::fill_column(0.0)
            .gap_step(gap::step::GROUP)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
            }),
    )
    .children((
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .wrap(true)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(
                Text::new(ui.now_t("script-import-title"))
                    .style({
                        let mut st = Type::Title.style();
                        Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                        st
                    })
                    .truncating(),
            ),
            widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                Type::Caption
                    .text(ui.now_t("script-import-hint"))
                    .truncating(),
            )),
            crate::ui::kit::button(ui.now_t("script-open-file"), || msg(ScriptMsg::PickFile)),
        )),
        widget(
            split_container
                .gap_step(gap::step::GROUP)
                .width(LengthSpec::Fill)
                .with_layout(|l| {
                    l.height = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.min_height = Some(LengthSpec::Px(0.0));
                    l.align_items = AlignSpec::Stretch;
                }),
        )
        .children((
            column(gap::step::CONTROL).children(fields),
            column(gap::step::TIGHT).children((caption(ui.now_t("script-preview")), preview(ui))),
        )),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .wrap(true)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                Type::Caption
                    .text(ui.now_t("script-stored-locally"))
                    .truncating(),
            )),
            widget(
                Button::new(ui.now_t("script-cancel"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("input-script-cancel")
            .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(msg(ScriptMsg::CancelImport))),
            start,
        )),
    ))
    .into_any()
}
