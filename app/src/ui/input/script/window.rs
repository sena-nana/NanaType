use super::super::*;
use super::import::import_pane_for;
use super::{NUMBER_W, form_open, grow_shrink, label, msg, progress, script_mode};
use crate::msg::{ScriptMsg, SettingsMsg};
use nana_ui::runtime::IconGlyph;
use nana_ui::runtime::view::AppTitleBarSlotsElExt as _;
use nanatype_core::script::LineState;

/// Sent lines the outline keeps in view above the current one.
const OUTLINE_CONTEXT: usize = 1;
/// Thickness of the progress track under the current line.
const PROGRESS_H: f32 = 4.0;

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
        l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
        l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
    }
    st.set_radius(Some(nana_ui_core::RadiusTier::Sm));
    if current {
        st.set_background(Some(SemanticColorRole::AccentSoft));
    }
    st.interaction.hovered.background = Some(if current {
        SemanticColorRole::AccentSoftHover
    } else {
        SemanticColorRole::Hover
    });
    let mut body = Type::Body.style();
    body.set_foreground(Some(tone));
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

/// The standalone Script companion window (`AppWindow::Script`).
pub(in crate::ui::input) fn window(ui: Ui) -> AnyView {
    let width = signal(crate::windows::SCRIPT_SIZE.0);
    let show_read = signal(false);

    let title_leading = dynamic(
        move || ui.chrome.locale.get(),
        move |_| {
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
        move || (ui.chrome.locale.get(), ui.input.script.get()),
        move |(_, view)| {
            let Some(view) = view.as_ref() else {
                return widget(Stack::row(0.0)).into_any();
            };
            let title = widget(Stack::row(0.0).with_layout(grow_shrink)).children(widget(
                Text::new(view.title.clone())
                    .style(Type::Strong.style())
                    .truncating(),
            ));
            let row = || {
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
            };
            let action = |key, disabled, kind, command: fn() -> ScriptMsg| {
                let mut button = Button::new(ui.now_t(key))
                    .kind(kind)
                    .size(ControlSize::Small);
                button.disabled = disabled;
                widget(button)
                    .key(key)
                    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg(command())))
            };
            let percent = 100.0 * view.cursor as f32 / view.lines.len().max(1) as f32;
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((
                widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::CONTROL)
                        .width(LengthSpec::Fill)
                        .padding_step(inset::step::BAR_X, inset::step::BAR_Y),
                )
                .children((
                    widget(row()).children((
                        title,
                        label(progress(ui, view), Type::Small, SemanticColorRole::Accent),
                    )),
                    widget(
                        Stack::row(0.0)
                            .width(LengthSpec::Fill)
                            .height(LengthSpec::Px(PROGRESS_H))
                            .surface(SemanticColorRole::Border),
                    )
                    .children(widget(
                        Stack::row(0.0)
                            .width(LengthSpec::Percent(percent))
                            .height(LengthSpec::Fill)
                            .surface(SemanticColorRole::Accent),
                    )),
                    widget(row().wrap(true)).children((
                        action(
                            "script-prev-short",
                            view.cursor == 0,
                            ButtonKind::Subtle,
                            || ScriptMsg::Back,
                        ),
                        action(
                            "script-skip-short",
                            view.finished(),
                            ButtonKind::Subtle,
                            || ScriptMsg::Skip,
                        ),
                        widget(Stack::spacer()),
                        action("script-restart-short", false, ButtonKind::Ghost, || {
                            ScriptMsg::Restart
                        }),
                    )),
                )),
                kit::rule(),
            ))
            .into_any()
        },
    );

    let empty_center = dynamic(
        move || ui.chrome.locale.get(),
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
            .children(crate::ui::kit::empty_card_with_action_view(
                ui,
                ti::FILE_TEXT,
                "script-empty-title",
                "script-empty",
                import_btn,
            ))
            .into_any()
        },
    )
    .visible(move || ui.input.script.with(Option::is_none));

    let body = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.input.script.get(),
                show_read.get(),
            )
        },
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
        move || {
            (
                ui.chrome.locale.get(),
                ui.input.script.with(Option::is_some),
            )
        },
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
                    crate::ui::kit::button(ui.now_t("script-new-short"), || {
                        msg(ScriptMsg::OpenImport { edit: false })
                    }),
                    crate::ui::kit::button(ui.now_t("script-edit-short"), || {
                        msg(ScriptMsg::OpenImport { edit: true })
                    }),
                    widget(Stack::spacer()),
                    crate::ui::kit::confirm(
                        *ui,
                        ui.now_t("script-close-confirm"),
                        ui.now_t("script-close"),
                        move |armed| {
                            widget(
                                Button::new(ui.now_t("script-close-short"))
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
        move || ui.chrome.locale.get(),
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
                        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetScript(true)));
                    }),
                )),
                crate::ui::kit::rule(),
            ))
            .into_any()
        },
    )
    .visible(move || !script_mode(ui) && ui.input.script.with(Option::is_some));

    let outline_pane = widget(Stack::fill_column(0.0).with_layout(|l| {
        l.min_height = Some(LengthSpec::Px(0.0));
        l.min_width = Some(LengthSpec::Px(0.0));
    }))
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
        .visible(move || ui.input.script.with(Option::is_some))
        .children(
            widget(
                Stack::column(0.0)
                    .padding_step(inset::step::PANEL, inset::step::PANEL)
                    .width(LengthSpec::Fill),
            )
            .children(body),
        ),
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
        import_pane_for(ui, width),
    ))
    .into_any()
}
