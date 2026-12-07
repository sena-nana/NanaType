//! Script mode in the input window: the bar over the editor, the lines that
//! follow under it, the sidebar's outline and the import form that takes the
//! editor's place while it is open.
use super::toolbar::{menu, tool, tool_button};
use super::*;
use crate::app::script::{Form, View};
use crate::msg::{ScriptMsg, WindowMsg};
use crate::windows::WindowKind;
use nana_ui::runtime::{Checkbox, IconGlyph, ToggleChanged};
use nanatype_core::script::{LONG_LINE_CHARS, LineState, SplitRules, split};

/// Lines the import preview lists; the count above it is always whole.
const PREVIEW_MAX: usize = 200;
/// The column of line numbers, wide enough for three digits.
const NUMBER_W: f32 = 28.0;
/// Sent lines the outline keeps in view above the current one.
const OUTLINE_CONTEXT: usize = 1;
/// Width below which the script import form stacks editor and preview vertically.
const IMPORT_STACK_BELOW: f32 = 520.0;
/// Minimum height of the script source editor when stacked vertically.
const SOURCE_MIN_H: f32 = 120.0;

pub(super) fn script_mode(ui: Ui) -> bool {
    ui.settings
        .with(|s| s.general.input_mode == InputMode::Script)
}

pub(super) fn form_open(ui: Ui) -> bool {
    ui.script_form.with(Option::is_some)
}

fn msg(m: ScriptMsg) -> Msg {
    Msg::Script(m)
}

fn grow_shrink(l: &mut nana_ui_core::LayoutStyle) {
    l.flex_grow = Some(1.0);
    l.flex_shrink = Some(1.0);
    l.min_width = Some(LengthSpec::Px(0.0));
}

fn label(text: String, kind: Type, color: SemanticColorRole) -> AnyView {
    widget(Text::new(text).style(kind.style()).color(color)).into_any()
}

/// A line as a full-width row that jumps to it.
fn line_row(
    key: String,
    number: String,
    text: String,
    tone: SemanticColorRole,
    current: bool,
    on: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Fill);
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_top = Some(LengthSpec::Px(inset::TIGHT));
        l.padding_bottom = Some(LengthSpec::Px(inset::TIGHT));
    }
    st.radius = Some(nana_ui_core::RadiusTier::Sm);
    if current {
        st.background = Some(SemanticColorRole::AccentSoft);
    }
    st.interaction.hovered.background = Some(if current {
        SemanticColorRole::AccentSoftHover
    } else {
        SemanticColorRole::Hover
    });
    let mut body = Type::Body.style();
    body.foreground = Some(tone);
    widget(
        Button::new("")
            .accessible_name(text.clone())
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .style(st),
    )
    .key(key)
    .children(
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            widget(
                Text::new(number)
                    .decorative()
                    .style(Type::Small.style())
                    .color(if current {
                        SemanticColorRole::AccentOnSoft
                    } else {
                        SemanticColorRole::Muted
                    }),
            )
            .bind(|t: &mut Text| {
                let l = Arc::make_mut(&mut t.style.layout);
                l.min_width = Some(LengthSpec::Px(NUMBER_W));
                l.flex_shrink = Some(0.0);
            }),
            widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                Text::new(text).decorative().style(body).truncating(),
            )),
        )),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on()))
    .into_any()
}

fn menu_item(
    label: String,
    open: Signal<bool>,
    m: impl Fn() -> ScriptMsg + Send + 'static,
) -> AnyView {
    widget(ActionMenuItem::new(label))
        .on_cx(move |_, _: &Activate, cx| {
            open.set(false);
            cx.dispatch_program_all(msg(m()));
        })
        .into_any()
}

fn progress(ui: Ui, view: &View) -> String {
    let total = view.lines.len();
    if view.finished() {
        ui.tr("script-progress-done", &[("total", total.into())])
    } else {
        ui.tr(
            "script-progress",
            &[("index", (view.cursor + 1).into()), ("total", total.into())],
        )
    }
}

fn step_tool(
    ui: Ui,
    icon: nana_ui::Icon,
    label_key: &'static str,
    disabled: bool,
    step: fn() -> ScriptMsg,
) -> AnyView {
    let label = ui.now_t(label_key);
    let mut b = tool_button(icon, label.clone(), label);
    b.disabled = disabled;
    widget(b)
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg(step())))
        .into_any()
}

/// Compact 1-line script bar above the editor in `InputMode::Script`.
pub(super) fn bar(ui: Ui) -> AnyView {
    let closing = signal(false);
    let open_script_btn = move || {
        widget(
            Button::new(ui.now_t("wb-open-script-window"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-script-open-window")
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Window(WindowMsg::Show(WindowKind::Script)));
        })
    };

    let content = dynamic(
        move || (ui.locale.get(), ui.script.get(), closing.get()),
        move |(_, view, confirming)| {
            let Some(view) = view else {
                closing.set_if_changed(false);
                return widget(
                    Stack::bar(0.0)
                        .gap_step(gap::step::CONTROL)
                        .wrap(true)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill)
                        .padding_step(inset::step::BAR_X, inset::step::TIGHT)
                        .surface(SemanticColorRole::AccentSoft),
                )
                .key("input-script-bar")
                .children((
                    widget(IconGlyph::new(ti::FILE_TEXT).size(icon::MD).decorative()).bind(
                        |g: &mut IconGlyph| {
                            g.style.foreground = Some(SemanticColorRole::AccentOnSoft);
                        },
                    ),
                    widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                        Text::new(ui.now_t("script-empty-title"))
                            .style(Type::Small.style())
                            .color(SemanticColorRole::AccentOnSoft)
                            .truncating(),
                    )),
                    crate::ui::kit::button(ui.now_t("script-import"), || {
                        msg(ScriptMsg::OpenImport { edit: false })
                    }),
                    open_script_btn(),
                ))
                .into_any();
            };
            if *confirming {
                return widget(
                    Stack::bar(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill)
                        .padding_step(inset::step::BAR_X, inset::step::TIGHT)
                        .surface(SemanticColorRole::AccentSoft),
                )
                .key("input-script-bar-confirm")
                .children((
                    widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                        Text::new(ui.now_t("script-close-confirm"))
                            .style(Type::Small.style())
                            .color(SemanticColorRole::Warning)
                            .truncating(),
                    )),
                    widget(
                        Button::new(ui.now_t("common-cancel"))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("input-script-close-cancel")
                    .on(move |_: &Activate| closing.set(false)),
                    widget(
                        Button::new(ui.now_t("script-close"))
                            .kind(ButtonKind::Danger)
                            .size(ControlSize::Small),
                    )
                    .key("input-script-close-confirm")
                    .on_cx(move |_, _: &Activate, cx| {
                        closing.set(false);
                        cx.dispatch_program_all(msg(ScriptMsg::Close));
                    }),
                ))
                .into_any();
            }
            let open = signal(false);
            let items = vec![
                menu_item(ui.now_t("script-restart"), open, || ScriptMsg::Restart),
                menu_item(ui.now_t("script-edit-source"), open, || {
                    ScriptMsg::OpenImport { edit: true }
                }),
                menu_item(ui.now_t("script-import-new"), open, || {
                    ScriptMsg::OpenImport { edit: false }
                }),
                widget(ActionMenuItem::new(ui.now_t("script-close")))
                    .on(move |_: &Activate| {
                        open.set(false);
                        closing.set(true);
                    })
                    .into_any(),
            ];
            widget(
                Stack::bar(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
                    .padding_step(inset::step::BAR_X, inset::step::TIGHT)
                    .surface(SemanticColorRole::AccentSoft),
            )
            .key("input-script-bar")
            .children((
                widget(IconGlyph::new(ti::FILE_TEXT).size(icon::MD).decorative()).bind(
                    |g: &mut IconGlyph| g.style.foreground = Some(SemanticColorRole::AccentOnSoft),
                ),
                widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                    Text::new(view.title.clone())
                        .style(Type::Strong.style())
                        .color(SemanticColorRole::AccentOnSoft)
                        .truncating(),
                )),
                label(
                    progress(ui, view),
                    Type::Small,
                    SemanticColorRole::AccentOnSoft,
                ),
                step_tool(
                    ui,
                    ti::ARROW_UP,
                    "script-back",
                    view.cursor == 0,
                    || ScriptMsg::Back,
                ),
                step_tool(
                    ui,
                    ti::ARROW_DOWN,
                    "script-skip",
                    view.finished(),
                    || ScriptMsg::Skip,
                ),
                menu(ti::DOTS, ui.now_t("script-menu"), open, items),
                open_script_btn(),
            ))
            .into_any()
        },
    );
    widget(Stack::column(0.0).width(LengthSpec::Fill))
        .key("input-script-bar-slot")
        .visible(move || script_mode(ui))
        .children((content, kit::rule()))
        .into_any()
}

/// The standalone Script companion window (`WindowKind::Script`).
pub(super) fn window(ui: Ui) -> AnyView {
    let width = signal(crate::windows::SCRIPT_SIZE.0);
    let show_read = signal(false);

    let title_leading = dynamic(
        move || (ui.locale.get(), ui.script.get()),
        move |(_, view)| {
            let count = view.as_ref().map(|view| {
                widget(
                    Stack::row(0.0)
                        .surface(SemanticColorRole::AccentSoft)
                        .radius(nana_ui_core::RadiusTier::Full)
                        .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                        .align(AlignSpec::Center)
                        .with_layout(|l| {
                            l.flex_shrink = Some(0.0);
                            l.pointer_events = Some(PointerEventsSpec::None);
                        }),
                )
                .children(widget(
                    Text::new(ui.tr(
                        "script-outline-count",
                        &[
                            ("total", view.lines.len().into()),
                            ("sent", view.sent.into()),
                        ],
                    ))
                    .style(Type::Micro.style())
                    .color(SemanticColorRole::AccentOnSoft),
                ))
            });
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.overflow_x = OverflowSpec::Hidden;
                        l.hit_test = Some(nana_ui_core::HitTestBehavior::Drag);
                        l.pointer_events = Some(PointerEventsSpec::None);
                    }),
            )
            .children((
                widget(IconGlyph::new(ti::FILE_TEXT).size(icon::SM).decorative()),
                widget(Stack::row(0.0).with_layout(|l| {
                    l.flex_shrink = Some(1.0);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.overflow_x = OverflowSpec::Hidden;
                    l.pointer_events = Some(PointerEventsSpec::None);
                }))
                .children(widget(
                    Text::new(ui.now_t("window-script"))
                        .style(Type::Strong.style())
                        .truncating(),
                )),
                count,
            ))
            .into_any()
        },
    );

    let title_bar = widget(
        nana_ui::runtime::AppTitleBar::new("")
            .edge_inset(inset::step::BAR_X)
            .drag_enabled(true)
            .show_window_controls(true),
    )
    .key("script-title-bar")
    .leading(
        widget(Stack::row(0.0).align(AlignSpec::Center).with_layout(|l| {
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.overflow_x = OverflowSpec::Hidden;
            l.hit_test = Some(nana_ui_core::HitTestBehavior::Drag);
            l.pointer_events = Some(PointerEventsSpec::None);
        }))
        .children(title_leading),
    );

    let controls_header = dynamic(
        move || (ui.locale.get(), ui.script.get()),
        move |(_, view)| {
            let Some(view) = view.as_ref() else {
                return widget(Stack::row(0.0)).into_any();
            };
            let title = widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                Text::new(view.title.clone())
                    .style(Type::Strong.style())
                    .truncating(),
            ));
            let step_controls = widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
                    .surface(SemanticColorRole::Surface)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((
                title,
                label(progress(ui, view), Type::Small, SemanticColorRole::Muted),
                step_tool(
                    ui,
                    ti::ARROW_UP,
                    "script-back",
                    view.cursor == 0,
                    || ScriptMsg::Back,
                ),
                step_tool(
                    ui,
                    ti::ARROW_DOWN,
                    "script-skip",
                    view.finished(),
                    || ScriptMsg::Skip,
                ),
                tool(ui, ti::REFRESH, "script-restart", || {
                    msg(ScriptMsg::Restart)
                }),
            ));
            widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
                l.flex_shrink = Some(0.0);
            }))
            .children((step_controls, crate::ui::kit::rule()))
            .into_any()
        },
    );

    let empty_center = dynamic(
        move || ui.locale.get(),
        move |_| {
            let import_btn = widget(
                Button::new(ui.now_t("script-import"))
                    .icon(ti::FILE_IMPORT)
                    .kind(ButtonKind::Primary)
                    .size(ControlSize::Small),
            )
            .key("script-window-empty-import")
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(msg(ScriptMsg::OpenImport { edit: false }));
            })
            .into_any();
            widget(
                Stack::fill_column(0.0)
                    .padding_step(inset::step::CARD, inset::step::CARD)
                    .align(AlignSpec::Center)
                    .justify(JustifySpec::Center)
                    .with_layout(|l| {
                        l.flex_grow = Some(1.0);
                        l.min_height = Some(LengthSpec::Px(0.0));
                    }),
            )
            .key("script-window-empty-center")
            .children(crate::ui::empty_state::card_with_action_view(
                ui,
                ti::FILE_TEXT,
                "script-empty-title",
                "script-empty",
                import_btn,
            ))
            .into_any()
        },
    )
    .visible(move || ui.script.with(Option::is_none));

    let body = dynamic(
        move || (ui.locale.get(), ui.script.get(), show_read.get()),
        move |(_, view, show_read_now)| {
            let Some(view) = view else {
                return widget(Stack::row(0.0)).into_any();
            };
            let first = if *show_read_now {
                0
            } else {
                view.cursor.saturating_sub(OUTLINE_CONTEXT)
            };
            let hidden = first;
            let mut rows: Vec<AnyView> = Vec::new();
            if hidden > 0 {
                let label = ui.tr("script-read-hidden", &[("count", hidden.into())]);
                rows.push(
                    widget(
                        Button::new(label)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("input-script-outline-read")
                    .on(move |_: &Activate| show_read.set(true))
                    .into_any(),
                );
            } else if *show_read_now && view.cursor > OUTLINE_CONTEXT {
                rows.push(
                    widget(
                        Button::new(ui.now_t("script-read-collapse"))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("input-script-outline-read")
                    .on(move |_: &Activate| show_read.set(false))
                    .into_any(),
                );
            }
            for (i, line) in view.lines.iter().enumerate().skip(first) {
                if line.paragraph && i > first {
                    rows.push(
                        widget(Stack::row(0.0).height(LengthSpec::Px(gap::CONTROL))).into_any(),
                    );
                }
                let tone = match line.state {
                    _ if i == view.cursor => SemanticColorRole::Text,
                    LineState::Sent => SemanticColorRole::Faint,
                    LineState::Skipped => SemanticColorRole::Faint,
                    LineState::Pending => SemanticColorRole::Muted,
                };
                let number = match line.state {
                    LineState::Sent if i != view.cursor => "✓".to_owned(),
                    _ => (i + 1).to_string(),
                };
                rows.push(line_row(
                    format!("input-script-line-{i}"),
                    number,
                    line.text.clone(),
                    tone,
                    i == view.cursor,
                    move || msg(ScriptMsg::Jump(i)),
                ));
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .width(LengthSpec::Fill),
            )
            .children(rows)
            .into_any()
        },
    );

    let actions = dynamic(
        move || (ui.locale.get(), ui.script.with(Option::is_some)),
        move |(_, has)| {
            if !*has {
                return widget(Stack::row(0.0)).into_any();
            }
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .surface(SemanticColorRole::Surface)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((
                crate::ui::kit::rule(),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
                        .wrap(true)
                        .width(LengthSpec::Fill),
                )
                .children((
                    crate::ui::kit::button(ui.now_t("script-import-new"), || {
                        msg(ScriptMsg::OpenImport { edit: false })
                    }),
                    crate::ui::kit::button(ui.now_t("script-edit-source"), || {
                        msg(ScriptMsg::OpenImport { edit: true })
                    }),
                    nanatype_frame::ui::controls::confirm(
                        *ui,
                        ui.now_t("script-close-confirm"),
                        ui.now_t("script-close"),
                        move |armed| {
                            widget(
                                Button::new(ui.now_t("script-close"))
                                    .kind(ButtonKind::Ghost)
                                    .size(ControlSize::Small),
                            )
                            .key("script-close-btn")
                            .on(move |_: &Activate| armed.set(true))
                            .into_any()
                        },
                        || msg(ScriptMsg::Close),
                    ),
                )),
            ))
            .into_any()
        },
    );

    let mode_banner = dynamic(
        move || ui.locale.get(),
        move |_| {
            widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
                l.flex_shrink = Some(0.0);
            }))
            .key("script-inactive-banner")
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
                    widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                        Text::new(ui.now_t("script-inactive-hint"))
                            .style(Type::Small.style())
                            .color(SemanticColorRole::AccentOnSoft),
                    )),
                    widget(
                        Button::new(ui.now_t("script-resume"))
                            .kind(ButtonKind::Primary)
                            .size(ControlSize::Small),
                    )
                    .key("script-resume-btn")
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Edit(Box::new(|s: &mut Settings| {
                            s.general.input_mode = InputMode::Script;
                        })));
                    }),
                )),
                crate::ui::kit::rule(),
            ))
            .into_any()
        },
    )
    .visible(move || !script_mode(ui) && ui.script.with(Option::is_some));

    let outline_pane = widget(
        Stack::fill_column(0.0).with_layout(|l| {
            l.min_height = Some(LengthSpec::Px(0.0));
            l.min_width = Some(LengthSpec::Px(0.0));
        }),
    )
    .visible(move || !form_open(ui))
    .children((
        controls_header,
        mode_banner,
        empty_center,
        widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
            l.height = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
        }))
        .key("input-script-outline-scroll")
        .visible(move || ui.script.with(Option::is_some))
        .children(widget(
            Stack::column(0.0)
                .padding_step(inset::step::PANEL, inset::step::PANEL)
                .width(LengthSpec::Fill),
        )
        .children(body)),
        actions,
    ));

    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .key("script-window")
    .on(move |e: &SizeChanged| {
        if (width.get_untracked() - e.width).abs() >= 4.0 {
            width.set(e.width);
        }
    })
    .children((
        title_bar,
        crate::ui::kit::rule(),
        outline_pane,
        import_pane_for(ui, Some(width)),
    ))
    .into_any()
}

fn edit_form(ui: Ui, f: impl FnOnce(&mut Form)) {
    if let Some(form) = ui.script_form.get_untracked() {
        let mut next = (*form).clone();
        f(&mut next);
        if next != *form {
            ui.script_form.set(Some(Arc::new(next)));
        }
    }
}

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
                ui.locale.get(),
                ui.script_form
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
    let form = ui.script_form.get_untracked().unwrap_or_default();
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

fn import_pane_for(ui: Ui, width: Option<Signal<f32>>) -> AnyView {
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
            let w = width.map_or_else(|| ui.input_width.get(), |s| s.get());
            (ui.locale.get(), w < IMPORT_STACK_BELOW)
        },
        move |(_, stacked)| import_body(ui, *stacked),
    ))
    .into_any()
}

fn import_body(ui: Ui, stacked: bool) -> AnyView {
    let fields = dynamic(
        move || ui.script_form.with(|f| f.as_ref().map(|f| f.revision)),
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
            let empty = ui.script_form.with(|f| {
                f.as_ref()
                    .is_none_or(|f| split(&f.source, &f.rules).is_empty())
            });
            if b.disabled != empty {
                b.disabled = empty;
            }
        })
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(msg(ScriptMsg::Start)));
    let column = |gap_step| {
        widget(Stack::fill_column(0.0).gap_step(gap_step).with_layout(move |l| {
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
        }))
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
