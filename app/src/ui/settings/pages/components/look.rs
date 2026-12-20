//! A component's look on its page: a sample of it in the skin it is drawn
//! in, and the fields of that skin's profile that are this component's own
//! (its text, and for the dialogue its colours, overflow and parts), saved
//! with the skin's other settings.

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

/// Whether `id` draws a message log, so its text defaults to the skin's
/// history text.
fn draws_log(id: &OverlayId) -> bool {
    matches!(id, OverlayId::History | OverlayId::Danmaku)
}

/// Where the rest of a built-in component's look is set, as a link.
fn elsewhere(ui: Ui, id: &OverlayId) -> Option<Row> {
    let (hint, route, label) = match id {
        OverlayId::Danmaku => (
            "components-look-danmaku-hint",
            SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
            "settings-subtab-history",
        ),
        OverlayId::Lyrics => (
            "components-look-lyrics-hint",
            SettingsRoute::Stream(StreamTab::Lyrics),
            "settings-subtab-lyrics",
        ),
        _ => return None,
    };
    Some(crate::ui::kit::row_text(
        ui.now_t(hint),
        None,
        super::super::history::page_link(ui, route, label),
    ))
}

/// Back to the skin's own: the component's text, and for the dialogue its
/// colours, overflow and parts.
fn reset(d: &mut preview::Draft, surface: &str) {
    d.clear_pane(surface);
    if surface == nanatype_settings::SURFACE_DISPLAY {
        d.clear_dialogue();
    }
}

/// The sample and the look of component `id`.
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
                fields.push(block(preview::dialogue_fields(ui, &skin_id, &base)));
            }
            fields.extend(elsewhere(ui, &id));
            fields.push(block(preview::save_bar(
                ui,
                &skin_id,
                base,
                fallback_font,
                reset,
                Some(surface),
            )));
            widget(
                Stack::column(0.0)
                    .gap_step(crate::ui::kit::gap::step::SECTION)
                    .width(LengthSpec::Fill),
            )
            .entity_ref(root)
            .key("component-look")
            .children((
                section(ui, "components-preview", vec![block(sample)]),
                // The anchor sits on the card: a switch over views lays out
                // no box of its own to scroll to.
                anchor("component-look", section(ui, "components-look", fields)),
            ))
            .into_any()
        },
    )
    .into_any()
}
