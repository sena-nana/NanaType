//! Independent floating popup window (`WindowKind::InputPopup`) anchored
//! directly above or below the slim Input Workbench.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{Activate, IconButton, Stack, Text};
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
        widget(Text::new(ui.now_t(title_key)).style(Type::Title.style())),
        widget(Stack::spacer()),
        widget(
            IconButton::new(ti::X, ui.now_t("playbook-close"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("playbook-close")),
        )
        .key("input-popup-close")
        .on_cx(move |_, _: &Activate, cx| {
            ui.input_popup.set(InputPopupPanel::None);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None)));
        }),
    ));

    let body_wrap = widget(
        Stack::fill_column(0.0)
            .padding_step(inset::step::PANEL, inset::step::CHIP_Y)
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
            InputPopupPanel::Windows => super::top_bar::windows_card(ui),
            InputPopupPanel::Appearance => super::top_bar::appearance_card(ui),
            InputPopupPanel::Output => super::top_bar::output_card(ui),
            InputPopupPanel::QuickSettings => super::quick_settings::card(ui),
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
