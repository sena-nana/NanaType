use super::super::toolbar::menu;
use super::super::*;
use super::{grow_shrink, label, msg, progress, script_mode, step_tool};
use crate::msg::{ScriptMsg, WindowMsg};
use crate::windows::AppWindow;
use nana_ui::runtime::IconGlyph;

pub(in crate::ui::input) fn empty_pill(ui: Ui) -> AnyView {
    let action = |icon, key| {
        let label = ui.now_t(key);
        widget(
            IconButton::new(icon, label.clone())
                .size(ControlSize::Small)
                .with_tooltip(label),
        )
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
            .surface(SemanticColorRole::AccentSoft)
            .radius(nana_ui_core::RadiusTier::Full)
            .with_layout(|l| {
                l.flex_shrink = Some(1.0);
                l.min_width = Some(LengthSpec::Px(0.0));
            }),
    )
    .key("input-script-empty-pill")
    .visible(move || script_mode(ui) && ui.input.script.with(Option::is_none))
    .children((
        widget(
            Text::new(ui.now_t("script-empty-title"))
                .style(Type::Micro.style())
                .color(SemanticColorRole::AccentOnSoft)
                .truncating(),
        ),
        action(ti::FILE_IMPORT, "script-import")
            .key("input-script-import")
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(msg(ScriptMsg::OpenImport { edit: false }));
            }),
        action(ti::EXTERNAL_LINK, "wb-open-script-window")
            .key("input-script-open-window")
            .on_cx(|_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Script)));
            }),
    ))
    .into_any()
}

/// Compact 1-line script bar above the editor while script is on.
pub(in crate::ui::input) fn bar(ui: Ui) -> AnyView {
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
            cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Script)));
        })
    };

    let content = dynamic(
        move || (ui.chrome.locale.get(), ui.input.script.get(), closing.get()),
        move |(_, view, confirming)| {
            let Some(view) = view else {
                closing.set_if_changed(false);
                return widget(Stack::row(0.0)).into_any();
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
                    |g: &mut IconGlyph| {
                        g.style
                            .set_foreground(Some(SemanticColorRole::AccentOnSoft))
                    },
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
                step_tool(ui, ti::ARROW_UP, "script-back", view.cursor == 0, || {
                    ScriptMsg::Back
                }),
                step_tool(ui, ti::ARROW_DOWN, "script-skip", view.finished(), || {
                    ScriptMsg::Skip
                }),
                menu(ti::DOTS, ui.now_t("script-menu"), open, items),
                open_script_btn(),
            ))
            .into_any()
        },
    );
    widget(Stack::column(0.0).width(LengthSpec::Fill))
        .key("input-script-bar-slot")
        .visible(move || script_mode(ui) && ui.input.script.with(Option::is_some))
        .children((content, kit::rule()))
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
