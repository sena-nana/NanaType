//! Independent floating popup window (`WindowKind::InputPopup`) anchored
//! directly above or below the slim Input Workbench.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{Activate, Button, IconButton, Stack, Text};
use nana_ui_core::{
    AlignSpec, ControlSize, LengthSpec, OverflowSpec, RadiusTier, SemanticColorRole,
};

use super::Ui;
use crate::msg::{Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, Type, gap, inset};

fn authoring_popup_shell(
    ui: Ui,
    key: &'static str,
    title_key: &'static str,
    body: AnyView,
) -> AnyView {
    let header = widget(
        Stack::bar(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::BAR_Y)
            .surface(SemanticColorRole::Surface)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        widget(
            Text::new(ui.now_t(title_key)).style({
                let mut st = Type::Title.style();
                std::sync::Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                st
            })
            .truncating(),
        ),
        widget(Stack::spacer()),
        widget(
            IconButton::new(ti::X, ui.now_t("playbook-close"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("playbook-close")),
        )
        .key("input-popup-close")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
        }),
    ));

    let body_wrap = widget(
        Stack::fill_column(0.0)
            .padding_step(inset::step::CARD, inset::step::BAR_Y)
            .with_layout(|l| {
                l.height = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
            }),
    )
    .children(body);

    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .key(key)
    .children((header, kit::rule(), body_wrap))
    .into_any()
}

/// Content view mounted in the transparent frameless `WindowKind::InputPopup`.
pub fn popup_window(ui: Ui) -> AnyView {
    let content = dynamic(
        move || (crate::ui::effective_input_popup(ui), ui.locale.get()),
        move |(panel, _)| match panel {
            InputPopupPanel::None => widget(Stack::row(0.0)).into_any(),
            InputPopupPanel::Stickers => authoring_popup_shell(
                ui,
                "input-popup-stickers",
                "dock-stickers",
                super::stickers::panel(ui),
            ),
            InputPopupPanel::Phrases => authoring_popup_shell(
                ui,
                "input-popup-phrases",
                "tb-phrases",
                super::workspace::phrases(ui),
            ),
            InputPopupPanel::Effects => authoring_popup_shell(
                ui,
                "input-popup-effects",
                "wb-drawer-effects",
                super::controls::panel(ui),
            ),
            InputPopupPanel::VoiceOptions => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-voice-options",
                ui.now_t("wb-voice-options-title"),
                widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::CONTROL)
                        .width(LengthSpec::Fill),
                )
                    .children((
                        crate::ui::speech::mode(ui),
                        crate::ui::speech::resume_only_action(ui),
                        widget(
                            Button::new(ui.now_t("speech-settings"))
                                .kind(ButtonKind::Subtle)
                                .size(ControlSize::Small),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            InputPopupPanel::None.show(ui, cx);
                            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                                page: crate::ui::settings::Page::AssetsVoice,
                                subtab: 1,
                                advanced: false,
                            }));
                        }),
                    ))
                    .into_any(),
            ),
            InputPopupPanel::Color => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-color",
                ui.now_t("tb-color"),
                super::panels::color_panel(ui),
            ),
            InputPopupPanel::Size => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-size",
                ui.now_t("tb-size"),
                super::panels::size_panel(ui),
            ),
            InputPopupPanel::Font => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-font",
                ui.now_t("tb-font"),
                super::panels::font_panel(ui),
            ),
            InputPopupPanel::Align => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-align",
                ui.now_t("tb-align"),
                super::panels::alignment_panel(ui),
            ),
            InputPopupPanel::Stroke => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-stroke",
                ui.now_t("tb-stroke"),
                super::panels::stroke_panel(ui),
            ),
            InputPopupPanel::Ruby => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-ruby",
                ui.now_t("tb-ruby"),
                super::panels::ruby_panel(ui),
            ),
            InputPopupPanel::CheatSheet => super::top_bar::overlay_card_shell(
                ui,
                "input-popup-cheatsheet",
                ui.now_t("tb-cheatsheet"),
                super::cheat_sheet::cheat_sheet(ui),
            ),
            InputPopupPanel::MoreTools => super::toolbar::more_tools_card(ui),
            InputPopupPanel::Appearance => super::top_bar::appearance_card(ui),
            InputPopupPanel::Output => super::top_bar::live_windows_card(ui),
            InputPopupPanel::QuickSettings => super::quick_settings::card(ui),
            InputPopupPanel::Mode => super::top_bar::mode_card(ui),
            InputPopupPanel::Character => super::top_bar::character_card(ui),
            InputPopupPanel::Playbook => crate::ui::playbook::overlay_panel(ui),
        },
    );

    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .radius(RadiusTier::Lg)
            .border(SemanticColorRole::BorderStrong, kit::HAIRLINE)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }),
    )
    .key("input-popup-shell")
    .children(content)
    .into_any()
}
