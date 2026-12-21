//! A component's preview and its own layout typography. Visual style and
//! font family are edited once on the outer skin card.

use nana_ui::runtime::view::{entity_ref, on_mount};
use nana_ui::runtime::{SizeChanged, Stack};

use super::*;
use crate::msg::SkinMsg;
use crate::ui::settings::preview;

/// The skin component `id` is drawn in: its own, else the one in use.
fn skin_of(s: &Settings, id: &OverlayId) -> String {
    id.skin_override(s)
        .map(str::trim)
        .filter(|skin| !skin.is_empty())
        .filter(|skin| !s.disabled_packages.iter().any(|p| p == skin))
        .unwrap_or(&s.skin.id)
        .to_owned()
}

fn draws_log(id: &OverlayId) -> bool {
    matches!(id, OverlayId::History | OverlayId::Danmaku)
}

fn reset(d: &mut preview::Draft, surface: &str) {
    d.clear_pane(surface);
    if surface == nanatype_settings::SURFACE_DISPLAY {
        d.clear_display_layout();
    }
}

/// The sample of component `id`.
pub(super) fn look(ui: Ui, id: OverlayId) -> AnyView {
    let key_id = id.clone();
    dynamic(
        move || {
            let skin = ui.chrome.settings.with(|s| skin_of(s, &key_id));
            let row = ui.media.skins.with(|rows| {
                rows.iter()
                    .find(|r| r.id == skin)
                    .map(|r| (r.error.is_none(), r.skin.is_some(), r.fallback_font))
            });
            (skin, row, ui.chrome.locale.get())
        },
        move |(skin_id, _, _)| {
            let skin_id = skin_id.clone();
            let row = ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == skin_id).cloned());
            let Some(row) = row.filter(|r| r.skin.is_some() && r.error.is_none()) else {
                return anchor(
                    "component-look",
                    section(
                        ui,
                        "components-look",
                        vec![block(hint(ui.now_t("skin-edit-unavailable")))],
                    ),
                );
            };
            let base = row.skin.clone().expect("checked above");
            let fallback_font = row.fallback_font;
            let surface = id.surface_key().into_owned();
            let width = signal(0.0_f32);
            let root = entity_ref::<Stack>();
            let ask = skin_id.clone();
            on_mount(move |cx| {
                if let Some(root) = root.get() {
                    let _ = cx.update(root, |_: &mut Stack, cx| {
                        cx.dispatch_program_all(Msg::Skin(SkinMsg::PreparePreview {
                            id: ask.clone(),
                            play: true,
                        }));
                    });
                }
            });
            let sample = widget(Stack::column(0.0).width(LengthSpec::Fill))
                .key("component-preview-column")
                .on(move |e: &SizeChanged| {
                    width.set_if_changed(e.width);
                })
                .children(preview::preview_stage(ui, row, width, Some(id.clone())));
            let mut fields = vec![block(preview::pane_fields(
                ui,
                &skin_id,
                &base,
                &surface,
                draws_log(&id),
            ))];
            if id == OverlayId::Display {
                fields.push(block(preview::display_layout_fields(ui, &skin_id)));
            }
            fields.push(block(preview::save_bar(
                ui,
                &skin_id,
                base,
                fallback_font,
                reset,
                Some(surface),
            )));
            widget(Stack::column(0.0).width(LengthSpec::Fill))
                .entity_ref(root)
                .key("component-look")
                .children((
                    section(ui, "components-preview", vec![block(sample)]),
                    anchor("component-look", section(ui, "components-look", fields)),
                ))
                .into_any()
        },
    )
    .into_any()
}
