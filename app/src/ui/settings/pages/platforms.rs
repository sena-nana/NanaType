//! The live platforms: one page, a segment per platform. The platform
//! switch sits in the page header.

use super::*;
use crate::msg::WindowMsg;

use crate::ui::sources::PlatformTab;
use nana_ui::runtime::Chip;

/// The platform switch, shown in the page header.
pub(super) fn tabs(ui: Ui) -> AnyView {
    let options: Vec<AnyView> = PlatformTab::ALL
        .iter()
        .copied()
        .map(|platform| {
            widget(
                Chip::new(ui.now_t(platform.label_key()))
                    .selected(ui.settings_ui.platform_tab.get_untracked() == platform)
                    .size(ControlSize::Small),
            )
            .key(format!("settings-platform-tab-{}", platform.label_key()))
            .bind(move |c: &mut Chip| {
                c.selected = ui.settings_ui.platform_tab.get() == platform;
            })
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsPlatform(platform)))
            })
            .into_any()
        })
        .collect();
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center),
    )
    .key("settings-platform-tabs")
    .children(options)
    .into_any()
}

pub(super) fn platforms(ui: Ui) -> AnyView {
    widget(Stack::column(0.0).gap_step(gap::step::GROUP))
        .children((
            anchor(
                "platforms",
                widget(Stack::row(0.0).width(LengthSpec::Fill)).children(tabs(ui)),
            ),
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Fill)
                    .padding_step(inset::step::CARD, inset::step::ROW_Y),
            )
            .children(
                widget(
                    Text::new("")
                        .style(Type::Caption.style())
                        .color(SemanticColorRole::Muted)
                        .width(LengthSpec::Fill),
                )
                .bind(move |t: &mut Text| {
                    let text = ui.tr("platforms-exclusive-hint", &[]);
                    if t.value != text {
                        t.value = text;
                    }
                }),
            ),
            dynamic(
                move || ui.settings_ui.platform_tab.get(),
                move |platform| {
                    let body = crate::ui::sources::platform_page(ui, *platform);
                    let body = match platform {
                        PlatformTab::Bilibili => anchor("bilibili", body),
                        PlatformTab::Twitch => anchor("twitch", body),
                        PlatformTab::Other => body,
                    };
                    let plat = *platform;
                    let comet_on = move || {
                        ui.chrome.settings.with(|s| match plat {
                            PlatformTab::Bilibili => {
                                s.integrations.bilibili.enabled
                                    && s.integrations.bilibili.source
                                        == nanatype_settings::BilibiliSource::Comet
                            }
                            PlatformTab::Other => s.integrations.comet.other_platforms,
                            PlatformTab::Twitch => false,
                        })
                    };
                    let adv = (plat != PlatformTab::Twitch).then(|| {
                        widget(Stack::column(0.0))
                            .visible(comet_on)
                            .children(collapsible_advanced(
                                ui,
                                "settings-advanced-title",
                                crate::ui::bilibili::comet_advanced(ui),
                            ))
                    });
                    crate::ui::kit::sections((body, adv))
                },
            ),
        ))
        .into_any()
}
