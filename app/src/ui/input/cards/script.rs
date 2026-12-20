//! The script card: the next line, filling the current one back in and a
//! step either way in its capsule, everything else the script bar used to
//! hold in its panel.

use super::*;
use crate::msg::{ScriptMsg, WindowMsg};
use crate::windows::AppWindow;

fn msg(m: ScriptMsg) -> Msg {
    Msg::Script(m)
}

/// What the capsule says: the line the next send loads, or why there is none.
fn next_line(ui: Ui) -> String {
    ui.input.script.with(|view| {
        let Some(view) = view else {
            return ui.now_t("script-empty-title");
        };
        if view.finished() {
            return super::super::script::progress(ui, view);
        }
        // While the editor holds the current line, the next one is after it.
        let next = view.cursor + usize::from(view.loaded);
        match view.lines.get(next) {
            Some(line) => ui.tr("script-pill-next", &[("text", line.text.clone().into())]),
            None => ui.now_t("script-pill-last"),
        }
    })
}

fn tone(ui: Ui) -> Tone {
    ui.input.script.with(|view| match view {
        None => Tone::Neutral,
        Some(v) if v.finished() => Tone::Success,
        Some(_) => Tone::Accent,
    })
}

/// A quick action on the script (fill in, step back or forward), disabled
/// where it would do nothing.
fn step(
    ui: Ui,
    key: &'static str,
    glyph: nana_ui::runtime::Icon,
    label_key: &'static str,
    blocked: fn(&crate::app::script::View) -> bool,
    m: fn() -> ScriptMsg,
) -> AnyView {
    let label = ui.now_t(label_key);
    let b = IconButton::new(glyph, label.clone())
        .compact(true)
        .kind(ButtonKind::Ghost)
        .with_tooltip(label);
    widget(b)
        .key(key)
        .bind(move |b: &mut IconButton| {
            let off = ui.input.script.with(|v| v.as_deref().is_none_or(blocked));
            if b.disabled != off {
                b.disabled = off;
            }
        })
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg(m())))
        .into_any()
}

fn at_start(v: &crate::app::script::View) -> bool {
    v.cursor == 0
}

fn at_end(v: &crate::app::script::View) -> bool {
    v.finished()
}

/// Nothing to fill in: the editor holds the current line already, or the
/// script is read to its end.
fn holds_line(v: &crate::app::script::View) -> bool {
    v.loaded || v.finished()
}

pub(super) fn capsule(ui: Ui, compact: bool) -> AnyView {
    let label = ui.now_t("cards-script");
    let face = move || Face {
        glyph: ti::FILE_TEXT,
        tone: tone(ui),
        text: next_line(ui),
    };
    let active = move || super::super::popup::is_panel_active(ui, InputPopupPanel::Script);
    let steps = (!compact).then(|| {
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .visible(move || ui.input.script.with(Option::is_some))
        .children((
            step(
                ui,
                "input-card-script-fill",
                ti::PENCIL_DOWN,
                "cards-script-fill",
                holds_line,
                || ScriptMsg::Fill,
            ),
            step(
                ui,
                "input-card-script-back",
                ti::ARROW_UP,
                "script-back",
                at_start,
                || ScriptMsg::Back,
            ),
            step(
                ui,
                "input-card-script-skip",
                ti::ARROW_DOWN,
                "script-skip",
                at_end,
                || ScriptMsg::Skip,
            ),
        ))
        .into_any()
    });
    let trigger = super::capsule(
        ui,
        "input-card-script".into(),
        label.clone(),
        compact,
        face,
        active,
        steps,
        move || vec![InputPopupPanel::Script.toggled(ui).show_msg()],
    );
    widget(Stack::row(0.0).with_layout(|l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Fill);
        l.pointer_events = Some(PointerEventsSpec::Auto);
    }))
    .visible(move || ui.chrome.settings.with(|s| s.general.script))
    .children(trigger)
    .into_any()
}

/// A small button that sends `m` and closes the card.
fn action(ui: Ui, key: &'static str, label_key: &'static str, m: fn() -> Msg) -> AnyView {
    widget(
        Button::new(ui.now_t(label_key))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key(key)
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(cx);
        cx.dispatch_program_all(m());
    })
    .into_any()
}

fn wrap_row() -> Stack {
    Stack::row(0.0)
        .gap_step(gap::step::TIGHT)
        .wrap(true)
        .align(AlignSpec::Center)
        .width(LengthSpec::Fill)
}

/// The script card's panel (`InputPopupPanel::Script`).
pub(in crate::ui::input) fn script_card(ui: Ui) -> AnyView {
    let body = dynamic(
        move || (ui.chrome.locale.get(), ui.input.script.get()),
        move |(_, view)| {
            let Some(view) = view else {
                return widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::CONTROL)
                        .width(LengthSpec::Fill),
                )
                .key("input-script-card-empty")
                .children((
                    widget(
                        Text::new(ui.now_t("script-empty"))
                            .style(Type::Small.style())
                            .color(SemanticColorRole::Muted),
                    ),
                    widget(wrap_row()).children(action(
                        ui,
                        "input-script-card-import",
                        "script-import",
                        || msg(ScriptMsg::OpenImport { edit: false }),
                    )),
                ))
                .into_any();
            };
            let summary = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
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
                            Text::new(view.title.clone())
                                .style({
                                    let mut st = Type::Strong.style();
                                    let l = Arc::make_mut(&mut st.layout);
                                    l.min_width = Some(LengthSpec::Px(0.0));
                                    l.flex_grow = Some(1.0);
                                    l.flex_shrink = Some(1.0);
                                    st
                                })
                                .truncating(),
                        ),
                        widget(
                            Text::new(super::super::script::progress(ui, view))
                                .style(Type::Small.style())
                                .color(SemanticColorRole::Muted),
                        )
                        .key("input-script-card-progress"),
                    )),
                    widget(
                        Text::new(next_line(ui))
                            .style(Type::Small.style())
                            .color(SemanticColorRole::Muted)
                            .truncating(),
                    )
                    .key("input-script-card-next"),
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::TIGHT)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        step_button(
                            ui,
                            "input-script-card-back",
                            ti::ARROW_UP,
                            "script-back",
                            view.cursor == 0,
                            || ScriptMsg::Back,
                        ),
                        step_button(
                            ui,
                            "input-script-card-skip",
                            ti::ARROW_DOWN,
                            "script-skip",
                            view.finished(),
                            || ScriptMsg::Skip,
                        ),
                    )),
                )),
            );
            let close = crate::ui::kit::confirm(
                *ui,
                ui.now_t("script-close-confirm"),
                ui.now_t("script-close"),
                move |armed| {
                    widget(
                        Button::new(ui.now_t("script-close"))
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("input-script-card-close")
                    .on(move |_: &Activate| armed.set(true))
                    .into_any()
                },
                || msg(ScriptMsg::Close),
            );
            let actions = widget(wrap_row()).children((
                action(ui, "input-script-card-restart", "script-restart", || {
                    msg(ScriptMsg::Restart)
                }),
                action(ui, "input-script-card-edit", "script-edit-source", || {
                    msg(ScriptMsg::OpenImport { edit: true })
                }),
                action(ui, "input-script-card-new", "script-import-new", || {
                    msg(ScriptMsg::OpenImport { edit: false })
                }),
                close,
            ));
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .key("input-script-card")
            .children((summary, actions))
            .into_any()
        },
    )
    .into_any();

    let footer = widget(wrap_row())
        .children((
            widget(
                Button::new(ui.now_t("wb-open-script-window"))
                    .icon(ti::EXTERNAL_LINK)
                    .icon_size(icon::SM)
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("input-script-card-window")
            .on_cx(|_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Script)));
            }),
            kit::spacer(),
            remove_button(ui, "input-script-card-remove", || {
                Msg::Settings(SettingsMsg::SetScript(false))
            }),
        ))
        .into_any();
    super::super::top_bar::overlay_card_shell_with_footer(
        "input-overlay-script",
        body,
        Some(footer),
    )
}

fn step_button(
    ui: Ui,
    key: &'static str,
    glyph: nana_ui::runtime::Icon,
    label_key: &'static str,
    disabled: bool,
    m: fn() -> ScriptMsg,
) -> AnyView {
    let mut b = Button::new(ui.now_t(label_key))
        .icon(glyph)
        .icon_size(icon::SM)
        .kind(ButtonKind::Subtle)
        .size(ControlSize::Small);
    b.disabled = disabled;
    widget(b)
        .key(key)
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg(m())))
        .into_any()
}

/// "Remove card": turns the card's feature off, which takes the card away.
pub(super) fn remove_button(ui: Ui, key: &'static str, m: fn() -> Msg) -> AnyView {
    widget(
        Button::new(ui.now_t("cards-remove"))
            .icon(ti::X)
            .icon_size(icon::SM)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key(key)
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(cx);
        cx.dispatch_program_all(m());
    })
    .into_any()
}
