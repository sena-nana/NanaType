//! The right column: the preview of what is selected and its settings, a
//! group at a time.

use nana_ui::runtime::view::{segmented_option, untrack};
use nana_ui::runtime::{SegmentedControl, SegmentedOptionChosen};

use super::*;
use crate::ui::preview::{change_effects, skin_of, staged};
use crate::ui::settings::{EditTab, preview};

/// `fields` of skin `skin` over the button that puts them back to the
/// skin's own.
fn resettable(
    ui: Ui,
    skin: &str,
    fields: impl IntoView,
    reset: impl Fn(&mut preview::Draft) + Send + 'static,
) -> Row {
    block((
        fields,
        widget(
            Stack::row(0.0)
                .justify(JustifySpec::End)
                .width(LengthSpec::Fill),
        )
        .children(preview::reset_button(ui, skin, reset)),
    ))
}

/// What is selected and how far its settings reach; the whole skin is
/// changed for another here and nowhere else.
fn header(ui: Ui, id: Option<OverlayId>) -> AnyView {
    let whole = id.is_none();
    let name = move || {
        let s = staged(*ui);
        match &id {
            Some(id) => name_in(ui, &s, id),
            None => ui.media.skins.with(|rows| {
                rows.iter()
                    .find(|r| r.id == s.skin.id)
                    .map_or_else(|| s.skin.id.clone(), |r| r.name.clone())
            }),
        }
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(crate::ui::kit::grow_column_step(gap::step::HAIR)).children((
            widget(Text::new(untrack(&name)).style(Type::Title.one_line()))
                .key("component-editor-title")
                .bind(move |t: &mut Text| {
                    let name = name();
                    if t.value != name {
                        t.value = name;
                    }
                }),
            whole.then(|| hint(ui.now_t("components-scope-skin"))),
        )),
        whole.then(|| skins::library_button(ui)),
    ))
    .into_any()
}

/// The groups of settings, as a segmented control.
fn tabs(ui: Ui, component: bool) -> AnyView {
    let options: Vec<AnyView> = EditTab::all(component)
        .iter()
        .copied()
        .map(|tab| {
            segmented_option(ui.now_t(tab.label_key(component)))
                .selected(move || ui.settings_ui.edit_tab.get().resolve(component) == tab)
                .on(move |_: &SegmentedOptionChosen| ui.settings_ui.edit_tab.set(tab))
                .into_any()
        })
        .collect();
    widget(
        SegmentedControl::new()
            .size(ControlSize::Small)
            .label(ui.now_t("components-tabs")),
    )
    .key("component-tabs")
    .children(options)
    .into_any()
}

pub(super) fn editor(ui: Ui) -> AnyView {
    dynamic(
        move || (open_component(ui), ui.chrome.locale.get()),
        move |(id, _)| {
            let id = id.clone();
            let component = id.is_some();
            let shown = id.clone();
            // The checkerboard is its own surface: a card would only frame it.
            let sample = preview::view(ui, signal(None), id.clone());
            let body = dynamic(
                move || ui.settings_ui.edit_tab.get().resolve(component),
                move |tab| match (&shown, tab) {
                    (None, EditTab::Effects) => effects(ui),
                    (None, _) => whole_skin(ui),
                    (Some(id), EditTab::Look) => look(ui, id),
                    (Some(id), EditTab::Window) => window_group(ui, id),
                    (Some(id), _) => template(ui, id),
                },
            );
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .key("component-editor")
            .children((
                anchor(
                    "component-editor",
                    widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::GROUP)
                            .width(LengthSpec::Fill),
                    )
                    .children((header(ui, id.clone()), sample)),
                ),
                tabs(ui, component),
                body,
            ))
            .into_any()
        },
    )
    .into_any()
}

/// `build` for the skin `skin` names, rebuilt when that skin or its params
/// change. A skin that does not load says so.
fn with_skin(
    ui: Ui,
    skin: impl Fn() -> String + Send + 'static,
    build: impl Fn(&SkinRow, Arc<nanatype_skin::PreparedSkin>) -> AnyView + Send + 'static,
) -> AnyView {
    dynamic(
        move || {
            let id = skin();
            let version = ui
                .media
                .skins
                .with(|rows| preview::param_schema_version(rows.iter().find(|r| r.id == id)));
            (id, version)
        },
        move |(id, _)| {
            let row = ui
                .media
                .skins
                .with_untracked(|rows| rows.iter().find(|r| r.id == *id).cloned());
            match row {
                Some(row) if row.error.is_none() => match row.skin.clone() {
                    Some(skin) => build(&row, skin),
                    None => hint(ui.now_t("skin-edit-unavailable")),
                },
                _ => hint(ui.now_t("skin-edit-unavailable")),
            }
        },
    )
    .into_any()
}

/// A skin's params, colours and font.
fn style_rows(ui: Ui, row: &SkinRow, skin: &Arc<nanatype_skin::PreparedSkin>) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    rows.extend(crate::ui::param_controls::view(*ui, &row.id, skin.clone()).map(block));
    rows.push(resettable(
        ui,
        &row.id,
        preview::style_fields(ui, &row.id, skin, row.fallback_font),
        |d| {
            d.clear_visual_style();
            d.params = Default::default();
        },
    ));
    rows
}

/// The whole skin: colours and font.
fn whole_skin(ui: Ui) -> AnyView {
    with_skin(
        ui,
        move || staged(*ui).skin.id.clone(),
        move |row, skin| section(ui, "", style_rows(ui, row, &skin)),
    )
}

/// The whole skin: how much it moves. The first three are part of the look
/// and wait to be applied; reloading files is not, and does not.
fn effects(ui: Ui) -> AnyView {
    let staged_switch =
        |key: &'static str,
         get: fn(&Settings) -> bool,
         set: fn(&mut crate::ui::preview::EffectsDraft, bool)| {
            row(
                ui,
                key,
                hint_key(key).as_deref(),
                widget(crate::ui::kit::compact_switch(untrack(|| {
                    get(&staged(*ui))
                })))
                .key(key)
                .bind(move |sw: &mut Switch| sw.checked = get(&staged(*ui)))
                .on(move |e: &ToggleChanged| change_effects(*ui, |d| set(d, e.checked)))
                .into_any(),
            )
        };
    let fps = |s: &Settings| Arc::<str>::from(s.skin.frame_rate.to_string());
    let mut rate = Select::new(Some(untrack(|| fps(&staged(*ui)))))
        .options(
            select_keys(
                ui,
                &[("30", "skins-frame-rate-30"), ("60", "skins-frame-rate-60")],
            )
            .into_iter()
            .map(|(v, l)| SelectOption::new(v, l))
            .collect::<Vec<_>>(),
        )
        .accessible_name(ui.now_t("skins-frame-rate"))
        .size(ControlSize::Small);
    crate::ui::kit::dense_width(Arc::make_mut(&mut rate.style.layout));
    section(
        ui,
        "",
        vec![
            anchor_row(
                "skins-advanced-effects",
                staged_switch(
                    "skins-advanced-effects",
                    |s| s.skin.advanced_effects,
                    |d, on| d.advanced = Some(on),
                ),
            ),
            staged_switch(
                "skins-motion",
                |s| s.skin.motion,
                |d, on| d.motion = Some(on),
            ),
            row(
                ui,
                "skins-frame-rate",
                None,
                widget(rate)
                    .key("skins-frame-rate")
                    .bind(move |s: &mut Select| {
                        let v = fps(&staged(*ui));
                        if s.value.as_ref() != Some(&v) {
                            s.value = Some(v);
                        }
                    })
                    .on(move |e: &SelectChanged| {
                        let fps = e
                            .value
                            .parse::<u32>()
                            .ok()
                            .filter(|fps| nanatype_settings::SKIN_FRAME_RATES.contains(fps));
                        change_effects(*ui, |d| d.frame_rate = fps);
                    })
                    .into_any(),
            ),
            anchor_row(
                "skins-hot-reload",
                toggle_row!(
                    ui,
                    "skins-hot-reload",
                    skin.hot_reload,
                    SettingsMsg::SetSkinHotReload
                ),
            ),
        ],
    )
}

/// A component's template: which one, what the skin's version of it does,
/// and what the template itself lets one choose.
fn template(ui: Ui, id: &OverlayId) -> AnyView {
    let mut rows: Vec<(Row, Shown)> = Vec::new();
    let link = |title: &str, text: &str, route: SettingsRoute, label: &str| {
        row(ui, title, Some(text), history::page_link(ui, route, label))
    };
    match id {
        OverlayId::Display => rows.push((
            anchor_row(
                "skins-single-line",
                row(
                    ui,
                    "components-tab-template",
                    None,
                    choices::template_select(ui, id),
                ),
            ),
            None,
        )),
        OverlayId::Lyrics | OverlayId::Custom(_) => rows.push((
            row(
                ui,
                "components-tab-template",
                None,
                choices::template_select(ui, id),
            ),
            None,
        )),
        OverlayId::History => rows.push((
            link(
                "components-content",
                "components-content-history",
                SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
                "settings-subtab-history",
            ),
            None,
        )),
        OverlayId::Danmaku => rows.push((
            link(
                "components-content",
                "components-content-danmaku",
                SettingsRoute::DanmakuHistory(DanmakuHistoryTab::History),
                "settings-subtab-history",
            ),
            None,
        )),
    }
    let own = id.clone();
    rows.push(shown_if(
        row(
            ui,
            "components-version",
            Some("components-version-hint"),
            choices::version_select(ui, id),
        ),
        move || choices::has_own_version(ui, &own),
    ));
    if *id == OverlayId::Display {
        // Nothing of it means anything to a single line.
        let fields = with_skin(
            ui,
            move || skin_of(&staged(*ui), &OverlayId::Display).to_owned(),
            move |row, skin| {
                widget(Stack::column(0.0).width(LengthSpec::Fill))
                    .children(resettable(
                        ui,
                        &row.id,
                        preview::display_template_fields(ui, &row.id, &skin),
                        |d| d.clear_display_layout(),
                    ))
                    .into_any()
            },
        );
        rows.push(shown_if(Row::inset(fields), move || {
            !crate::windows::display_single_line(&staged(*ui))
        }));
    }
    let with = id.clone();
    rows.push(shown_if(block(choices::params(ui, id)), move || {
        choices::has_params(ui, &with)
    }));
    let counts = id.clone();
    rows.push(shown_if(
        row(
            ui,
            "windows-custom-stats-row",
            Some("windows-custom-stats-hint"),
            crate::ui::kit::button(ui.now_t("windows-custom-stats-reset"), || {
                Msg::ResetChatStats
            }),
        ),
        move || choices::reads_stats(ui, &counts),
    ));
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((choices::compat_banner(ui, id), section_with(ui, "", rows)))
    .into_any()
}

/// A component's look: the skin it wears and its own typography in it.
fn look(ui: Ui, id: &OverlayId) -> AnyView {
    let (worn, id) = (id.clone(), id.clone());
    let wears = row(ui, "components-skin", None, choices::skin_select(ui, &id));
    let surface_id = id.clone();
    let own = with_skin(
        ui,
        {
            let worn = worn.clone();
            move || skin_of(&staged(*ui), &worn).to_owned()
        },
        move |row, skin| {
            let id = &surface_id;
            let surface = id.surface_key().into_owned();
            let log = matches!(id, OverlayId::History | OverlayId::Danmaku);
            let display = *id == OverlayId::Display;
            let fields = preview::pane_fields(ui, &row.id, &skin, &surface, log);
            let parts = display.then(|| preview::display_part_fields(ui, &row.id));
            widget(Stack::column(0.0).width(LengthSpec::Fill))
                .children(resettable(ui, &row.id, (fields, parts), move |d| {
                    d.clear_pane(&surface);
                    if display {
                        d.clear_display_parts();
                    }
                }))
                .into_any()
        },
    );
    // Colours and font belong to the skin. The main skin's are edited with
    // the whole skin; one only components wear has no other place.
    let style = dynamic(
        move || {
            let s = staged(*ui);
            let skin = skin_of(&s, &worn);
            (skin != s.skin.id).then(|| skin.to_owned())
        },
        move |own| match own {
            Some(own) => {
                let own = own.clone();
                with_skin(
                    ui,
                    move || own.clone(),
                    move |row, skin| {
                        crate::ui::kit::section_titled(
                            Some(ui.tr(
                                "components-own-style",
                                &[("name", row.name.as_str().into())],
                            )),
                            style_rows(ui, row, &skin)
                                .into_iter()
                                .map(|r| (r, None))
                                .collect(),
                        )
                    },
                )
            }
            None => section(
                ui,
                "",
                vec![row(
                    ui,
                    "skins-tab-style",
                    Some("components-style-hint"),
                    widget(
                        Button::new(ui.now_t("components-style-open"))
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Subtle),
                    )
                    .key("component-open-skin")
                    .on(move |_: &Activate| {
                        ui.settings_ui.edit_tab.set(EditTab::Look);
                        list::select(ui, None);
                    })
                    .into_any(),
                )],
            ),
        },
    );
    anchor(
        "component-look",
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::GROUP)
                .width(LengthSpec::Fill),
        )
        .children((section(ui, "", vec![wears, Row::inset(own)]), style)),
    )
}

/// A component's window. None of it waits to be applied.
fn window_group(ui: Ui, id: &OverlayId) -> AnyView {
    let mut rows = window::window_rows(ui, id);
    if matches!(
        id,
        OverlayId::Display | OverlayId::Lyrics | OverlayId::Custom(_)
    ) {
        rows.extend(window::text_rows(ui, id));
    }
    if !matches!(id, OverlayId::Display | OverlayId::History) {
        rows.push((remove_row(ui, id), None));
    }
    section_with(ui, "", rows)
}
