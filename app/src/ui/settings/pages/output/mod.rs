mod capture;
mod obs_wizard;
mod performance;
mod spout;

use super::*;

/// How an output's settings are read and written.
type Read = fn(&Settings) -> &nanatype_settings::SpoutOutput;
type Write = fn(&mut Settings) -> &mut nanatype_settings::SpoutOutput;

pub(super) fn output(ui: Ui) -> AnyView {
    let mut senders = vec![spout::igpu_warning_row(ui)];
    senders.extend(
        [
            spout::spout_rows(ui, WindowKind::Display, "output-display", None),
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
    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
        .children((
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
        .into_any()
}

pub(super) fn output_advanced(ui: Ui) -> AnyView {
    widget(Stack::column(0.0).gap_step(gap::step::SECTION))
        .children((
            obs_wizard::obs_link(ui),
            // GPU and CPU scheduling are Windows controls.
            cfg!(windows).then(|| section(ui, "output-performance", performance::performance(ui))),
        ))
        .into_any()
}
