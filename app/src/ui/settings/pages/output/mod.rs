mod capture;
mod obs_wizard;
mod performance;
mod spout;

pub(crate) use spout::spout_plugin;

use super::*;

/// How an output's settings are read and written.
type Read = fn(&Settings) -> &nanatype_settings::SpoutOutput;
type Write = fn(&mut Settings) -> &mut nanatype_settings::SpoutOutput;

pub(super) fn output(ui: Ui) -> AnyView {
    let mut senders = vec![spout::igpu_warning_row(ui)];
    senders.extend(
        [
            spout::spout_rows(ui, WindowKind::Display, "output-display", None),
            spout::spout_rows(ui, WindowKind::Lyrics, "output-lyrics", None),
            spout::spout_rows(ui, WindowKind::History, "output-history", None),
            spout::spout_rows(
                ui,
                WindowKind::Danmaku,
                "output-danmaku",
                Some(|s| s.history.chat.separate),
            ),
        ]
        .into_iter()
        .flatten(),
    );
    crate::ui::kit::sections((
        section(ui, "output-obs-title", vec![obs_wizard::obs_guide(ui)]),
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
        cfg!(windows).then(|| section(ui, "output-performance", performance::performance(ui))),
    ))
}
