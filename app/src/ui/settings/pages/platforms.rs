//! The live platforms: one page, a segment per platform. The platform
//! switch sits in the page header.

use super::*;
use crate::msg::WindowMsg;

use crate::ui::sources::PlatformTab;
use nana_ui::runtime::view::segmented_option;
use nana_ui::runtime::{SegmentedControl, SegmentedOptionChosen};

/// The platform switch, shown in the page header.
pub(super) fn tabs(ui: Ui) -> AnyView {
    let options: Vec<AnyView> = PlatformTab::ALL
        .iter()
        .copied()
        .map(|platform| {
            segmented_option(ui.now_t(platform.label_key()))
                .selected(move || ui.platform_tab.get() == platform)
                .on_cx(move |_, _: &SegmentedOptionChosen, cx| {
                    cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsPlatform(platform)))
                })
                .into_any()
        })
        .collect();
    widget(
        SegmentedControl::new()
            .size(ControlSize::Small)
            .label(ui.now_t("settings-platforms")),
    )
    .key("settings-platform-tabs")
    .children(options)
    .into_any()
}

pub(super) fn platforms(ui: Ui) -> AnyView {
    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
        .children((
            tabs(ui),
            dynamic(
                move || ui.platform_tab.get(),
                move |platform| {
                    let body = crate::ui::sources::platform_page(ui, *platform);
                    let plat = *platform;
                    let comet_on = move || {
                        ui.settings.with(|s| match plat {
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
                    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
                        .children((body, adv))
                        .into_any()
                },
            ),
        ))
        .into_any()
}
