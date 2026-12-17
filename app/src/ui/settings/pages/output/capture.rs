use crate::msg::ObsMsg;
use crate::windows::OverlayId;

use super::super::*;
use super::spout::size_text;

/// The OBS source choices: none, then the program scene's inputs (capture
/// sources first), then the saved source when this scene lacks it.
fn source_options(ui: Ui, id: &OverlayId) -> Vec<(String, String)> {
    let locale = ui.chrome.locale.get();
    let saved = ui.chrome.settings.with(|s| {
        id.output(s)
            .map(|o| o.obs_source.clone())
            .unwrap_or_default()
    });
    let mut options = vec![(String::new(), I18N.t_in(locale, "obs-source-none"))];
    ui.status.obs.with(|state| {
        if let Some(scene) = state.scene.as_deref() {
            for item in crate::app::obs::candidates(scene) {
                options.push((item.source.clone(), item.source.clone()));
            }
        }
    });
    if !saved.is_empty() && !options.iter().any(|(v, _)| *v == saved) {
        let label = I18N.tr_in(
            locale,
            "obs-source-absent",
            &[("name", saved.clone().into())],
        );
        options.push((saved, label));
    }
    options
}

/// What sets the output's size now, as the source row's hint.
pub(super) fn sizing_hint(ui: Ui, id: &OverlayId) -> Option<String> {
    use crate::app::obs::Sizing;
    let locale = ui.chrome.locale.get();
    let state = ui.status.obs.get();
    let sizing = ui.chrome.settings.with(|s| {
        id.output(s)
            .map(|o| crate::app::obs::sizing(s, &state, o))
            .unwrap_or(Sizing::Manual)
    });
    let scene_arg = |scene: String| [("scene", scene.into())];
    Some(match sizing {
        Sizing::Manual => I18N.t_in(locale, "obs-size-pick"),
        Sizing::Offline => I18N.t_in(locale, "obs-size-offline"),
        Sizing::Missing { scene } => I18N.tr_in(locale, "obs-size-missing", &scene_arg(scene)),
        Sizing::NoBounds { scene } => I18N.tr_in(locale, "obs-size-no-bounds", &scene_arg(scene)),
        Sizing::Following { bounds, size } => {
            let boxed = [bounds[0].round() as u32, bounds[1].round() as u32];
            if boxed == size {
                I18N.tr_in(
                    locale,
                    "obs-size-following",
                    &[("size", size_text(size).into())],
                )
            } else {
                I18N.tr_in(
                    locale,
                    "obs-size-clamped",
                    &[
                        ("box", size_text(boxed).into()),
                        ("size", size_text(size).into()),
                    ],
                )
            }
        }
    })
}

/// Which OBS source this output is, and where its size comes from; a
/// source without a bounding box gets a notice card below the row, with a
/// button that turns one on.
pub(super) fn obs_source_row(ui: Ui, id: OverlayId) -> Row {
    let hint_id = id.clone();
    let row = row_live_hint(
        ui,
        "obs-source",
        move || sizing_hint(ui, &hint_id),
        source_select(ui, id.clone()),
    );
    Row::inset(widget(Stack::column(0.0)).children((row, bounds_notice(ui, id))))
}

/// The select of the OBS source an output is.
pub(super) fn source_select(ui: Ui, id: OverlayId) -> AnyView {
    let id_opts = id.clone();
    let id_get = id.clone();
    live_select(
        ui,
        move || source_options(ui, &id_opts),
        move |s| {
            id_get
                .output(s)
                .map(|o| o.obs_source.clone())
                .unwrap_or_default()
        },
        move |v| SettingsMsg::SetOutputObsSource {
            target: id.clone(),
            source: v.to_owned(),
        },
    )
}

/// While the output's source has no bounding box: a notice with a button
/// that turns one on.
pub(super) fn bounds_notice(ui: Ui, id: OverlayId) -> AnyView {
    let check_id = id.clone();
    let no_bounds = move || {
        let state = ui.status.obs.get();
        ui.chrome.settings.with(|s| {
            check_id.output(s).is_some_and(|o| {
                matches!(
                    crate::app::obs::sizing(s, &state, o),
                    crate::app::obs::Sizing::NoBounds { .. }
                )
            })
        })
    };
    widget(
        Stack::column(0.0)
            .padding_xy(inset::CARD, 0.0)
            .with_layout(|l| l.padding_bottom = Some(LengthSpec::Px(inset::ROW_Y))),
    )
    .visible(no_bounds)
    .children(
        // One line beside a taller button: centred, not top-aligned.
        nana_ui::runtime::view::callout(
            ti::ALERT_TRIANGLE,
            StatusTone::Warning,
            ui.now_t("obs-bounds-notice"),
        )
        .trailing(primary(ui, "obs-fit-bounds", move || {
            Msg::Obs(ObsMsg::FitBounds(id.clone()))
        }))
        .css(nana_ui::runtime::view::css! { align-items: center; }),
    )
    .into_any()
}
