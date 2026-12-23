//! A card per custom scene (`overlays.custom`): its name and whether it is
//! on screen or sent out in the capsule; quick switches for its window,
//! output and lock in its panel. What it shows, its window and its removal
//! are on its page under Settings › Components, which the card's gear opens.

use super::*;
use crate::windows::OverlayId;

/// A scene's own name, or its template's when it has none. A new scene is
/// labeled with its id (`scene-1`), which names nothing to the user, so that
/// counts as none.
fn scene_name(ui: Ui, id: &str) -> String {
    let (label, template) = ui.chrome.settings.with(|s| {
        s.overlays
            .custom
            .iter()
            .find(|c| c.id == id)
            .map(|c| {
                (
                    c.label.trim().to_owned(),
                    c.overlay.template.clone().unwrap_or_default(),
                )
            })
            .unwrap_or_default()
    });
    if !label.is_empty() && label != id {
        return label;
    }
    let tag = ui.chrome.locale.get().tag();
    let skin = ui.display.skin.get_untracked();
    let external = ui.scene.external_templates.get_untracked();
    crate::canvas::resolve_overlay_template(&template, &skin, Some(&*external), false)
        .map(|r| nanatype_pkg::localized(&r.spec.name, tag, ""))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.to_owned())
}

fn scene_tone(ui: Ui, id: &str) -> Tone {
    let link = ui
        .status
        .output
        .with(|o| o.get(&OverlayId::Custom(id.to_owned())).clone());
    match link {
        crate::ui::LinkState::Error(_) => Tone::Danger,
        crate::ui::LinkState::Connected(_) => Tone::Success,
        _ if ui.chrome.settings.with(|s| {
            s.overlays
                .custom
                .iter()
                .any(|c| c.id == id && c.overlay.visible)
        }) =>
        {
            Tone::Accent
        }
        _ => Tone::Neutral,
    }
}

/// The id of the scene at `index`, as settings hold it now.
fn id_at(ui: Ui, index: usize) -> Option<String> {
    ui.chrome
        .settings
        .with(|s| s.overlays.custom.get(index).map(|c| c.id.clone()))
}

/// One capsule per custom scene, in their settings order.
pub(super) fn capsules(ui: Ui, compact: bool) -> AnyView {
    dynamic(
        move || {
            ui.chrome.settings.with(|s| {
                s.overlays
                    .custom
                    .iter()
                    .map(|c| c.id.clone())
                    .collect::<Vec<_>>()
            })
        },
        move |ids| {
            let items: Vec<AnyView> = ids
                .iter()
                .enumerate()
                .map(|(index, id)| scene_capsule(ui, compact, index, id.clone()))
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .with_layout(|l| {
                        l.align_items = AlignSpec::End;
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.max_width = Some(LengthSpec::Fill);
                        l.pointer_events = Some(PointerEventsSpec::None);
                    }),
            )
            .key("input-card-scenes")
            .children(items)
            .into_any()
        },
    )
    .into_any()
}

fn scene_capsule(ui: Ui, compact: bool, index: usize, id: String) -> AnyView {
    // Copy closures read the scene by its place; the list is rebuilt when
    // scenes come or go, so the place stays this scene's.
    let face = move || {
        let id = id_at(ui, index).unwrap_or_default();
        Face {
            glyph: ti::LAYOUT_BOARD,
            tone: scene_tone(ui, &id),
            text: scene_name(ui, &id),
        }
    };
    let open_here = move || {
        ui.input
            .scene_card
            .with(|open| open.is_some() && open.as_deref() == id_at(ui, index).as_deref())
    };
    let active =
        move || super::super::popup::is_panel_active(ui, InputPopupPanel::Scene) && open_here();
    let press_id = id.clone();
    let trigger = capsule(
        ui,
        format!("input-card-scene-{id}"),
        ui.tr("cards-scene-label", &[("name", scene_name(ui, &id).into())]),
        compact,
        face,
        active,
        None,
        move || {
            let shown = ui.input.popup.get_untracked() == InputPopupPanel::Scene
                && ui
                    .input
                    .scene_card
                    .with_untracked(|o| o.as_deref() == Some(&press_id));
            if shown {
                vec![InputPopupPanel::None.show_msg()]
            } else {
                ui.input.scene_card.set(Some(press_id.clone()));
                vec![InputPopupPanel::Scene.show_msg()]
            }
        },
    );
    widget(Stack::row(0.0).with_layout(|l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.max_width = Some(LengthSpec::Fill);
        l.pointer_events = Some(PointerEventsSpec::Auto);
    }))
    .children(trigger)
    .into_any()
}

/// The open scene card's panel (`InputPopupPanel::Scene`). Every scene
/// opens in the one card popover, so the panel follows the scene picked
/// rather than the one it was first built for.
pub(in crate::ui::input) fn scene_card(ui: Ui) -> AnyView {
    dynamic(
        move || ui.input.scene_card.get(),
        move |id| match id {
            Some(id) => scene_card_for(ui, id.clone()),
            None => widget(Stack::row(0.0)).into_any(),
        },
    )
    .into_any()
}

fn scene_card_for(ui: Ui, id: String) -> AnyView {
    let target = OverlayId::Custom(id.clone());
    let read = |id: String, f: fn(&nanatype_settings::SceneOverlayConfig) -> bool| {
        move || {
            ui.chrome
                .settings
                .with(|s| s.overlays.custom.iter().any(|c| c.id == id && f(c)))
        }
    };
    let (t_vis, t_out, t_lock) = (target.clone(), target.clone(), target.clone());
    let out_id = id.clone();
    let switches =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(kit::rows(vec![
            kit::switch_row(
                ui.now_t("cards-window"),
                "input-scene-card-window",
                read(id.clone(), |c| c.overlay.visible),
                move |v| {
                    Msg::Settings(SettingsMsg::SetOverlayVisible {
                        target: t_vis.clone(),
                        visible: v,
                    })
                },
            ),
            kit::switch_row(
                ui.now_t(if cfg!(target_os = "macos") {
                    "output-syphon"
                } else {
                    "output-spout"
                }),
                "input-scene-card-spout",
                move || {
                    ui.chrome
                        .settings
                        .with(|s| s.output.custom.get(&out_id).is_some_and(|o| o.enabled))
                },
                move |v| {
                    Msg::Settings(SettingsMsg::SetOutputEnabled {
                        target: t_out.clone(),
                        enabled: v,
                    })
                },
            ),
            kit::switch_row(
                ui.now_t("windows-lock-locked-short"),
                "input-scene-card-lock",
                read(id.clone(), |c| {
                    c.overlay.lock == nanatype_settings::Lock::Locked
                }),
                move |v| {
                    Msg::Settings(SettingsMsg::SetOverlayLock {
                        target: t_lock.clone(),
                        lock: if v {
                            nanatype_settings::Lock::Locked
                        } else {
                            nanatype_settings::Lock::Interactive
                        },
                    })
                },
            ),
        ]));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .key("input-scene-card")
    .children(switches)
    .into_any();

    // The head names the scene and follows a rename; its gear opens the
    // scene's own page, where its template, params, window and removal are.
    let title_id = id.clone();
    let settings_label = ui.tr("components-open", &[("name", scene_name(ui, &id).into())]);
    let head = super::super::top_bar::CardHead::new(ti::LAYOUT_BOARD, scene_name(ui, &id))
        .title_with(move || scene_name(ui, &title_id))
        .settings("input-scene-card-settings", settings_label, move || {
            Msg::Window(crate::msg::WindowMsg::SettingsComponent(
                target.clone(),
                crate::ui::settings::EditTab::Template,
            ))
        });
    super::super::top_bar::overlay_card_shell("input-overlay-scene", head, body)
}
