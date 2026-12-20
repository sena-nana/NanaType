mod capture;
mod obs_wizard;
mod performance;
mod spout;

pub(crate) use spout::{spout_plugin, spout_plugin_with};

use crate::windows::OverlayId;

use super::*;

pub(super) fn output(ui: Ui) -> AnyView {
    let mut senders = vec![spout::igpu_warning_row(ui)];
    senders.extend(
        [
            spout::spout_rows(ui, OverlayId::Display, ui.now_t("output-display"), None),
            spout::spout_rows(ui, OverlayId::Lyrics, ui.now_t("output-lyrics"), None),
            spout::spout_rows(ui, OverlayId::History, ui.now_t("output-history"), None),
            spout::spout_rows(
                ui,
                OverlayId::Danmaku,
                ui.now_t("output-danmaku"),
                Some(|s| s.history.chat.separate),
            ),
        ]
        .into_iter()
        .flatten(),
    );
    let custom_block = shown_if(
        Row::inset(dynamic(
            move || {
                let ids: Vec<(String, String)> = ui.chrome.settings.with(|s| {
                    s.overlays
                        .custom
                        .iter()
                        .map(|c| {
                            let label = if c.label.trim().is_empty() {
                                c.id.clone()
                            } else {
                                c.label.clone()
                            };
                            (c.id.clone(), label)
                        })
                        .collect()
                });
                (ids, ui.chrome.locale.get())
            },
            move |(ids, _)| {
                let children: Vec<AnyView> = ids
                    .iter()
                    .flat_map(|(cid, label)| {
                        spout::spout_rows(ui, OverlayId::Custom(cid.clone()), label.clone(), None)
                    })
                    .map(|(row, shown)| match shown {
                        Some(cond) => widget(Stack::column(0.0))
                            .visible(cond)
                            .children(Row::inset(row))
                            .into_any(),
                        None => Row::inset(row).into_any(),
                    })
                    .collect();
                widget(Stack::column(0.0)).children(children)
            },
        )),
        move || ui.chrome.settings.with(|s| !s.overlays.custom.is_empty()),
    );
    senders.push(custom_block);
    crate::ui::kit::sections((
        anchor(
            "output-obs",
            section(ui, "output-obs-title", vec![obs_wizard::obs_guide(ui)]),
        ),
        section_with(
            ui,
            if cfg!(target_os = "macos") {
                "output-syphon"
            } else {
                "output-spout"
            },
            senders,
        ),
    ))
}

pub(super) fn output_advanced(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
        obs_wizard::obs_link(ui),
        // GPU and CPU scheduling are Windows controls.
        cfg!(windows).then(|| {
            anchor(
                "output-performance",
                section(ui, "output-performance", performance::performance(ui)),
            )
        }),
    ))
}
