//! Reactive skin preview stage: swaps placeholder for prepared surfaces
//! without remounting the surrounding editor controls.
use std::sync::Arc;

use nana_ui::runtime::Stack;
use nana_ui::runtime::view::{AnyView, IntoView, Signal, dynamic, widget};
use nana_ui_core::LengthSpec;

use super::{
    draft, stage_component, stage_component_placeholder, stage_pair, stage_pair_placeholder,
};
use crate::ui::kit::gap;
use crate::ui::{SkinRow, Ui};

/// Skin `row`'s sample: the dialogue and the history, or one component.
pub(in crate::ui::settings) fn preview_stage(
    ui: Ui,
    row: SkinRow,
    width: Signal<f32>,
    component: Option<crate::windows::OverlayId>,
) -> AnyView {
    let skin_id = row.id.clone();
    dynamic(
        move || {
            (
                ui.media
                    .skin_preview
                    .with(|p| p.as_ref().map(|p| Arc::as_ptr(p) as usize)),
                ui.chrome.locale.get(),
            )
        },
        move |(_, locale)| {
            let current_row = ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == skin_id).cloned())
                .unwrap_or_else(|| row.clone());
            let prepared = ui
                .media
                .skin_preview
                .with_untracked(|p| p.clone().filter(|p| p.shows(&current_row, locale.tag())));
            let body = match prepared.as_ref() {
                Some(p) => {
                    p.assets.pick_families(&draft(ui, &skin_id).fonts());
                    let urls = current_row.image_urls.clone();
                    match component.clone() {
                        Some(c) => stage_component(*ui, p.assets.clone(), urls, width, c),
                        None => stage_pair(*ui, p.assets.clone(), urls, width),
                    }
                }
                None => {
                    let skin = current_row.skin.as_ref().expect("checked in view_in");
                    match &component {
                        Some(c) => stage_component_placeholder(*ui, skin, width, c),
                        None => stage_pair_placeholder(*ui, skin, width),
                    }
                }
            };
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .children(body)
            .into_any()
        },
    )
    .into_any()
}
