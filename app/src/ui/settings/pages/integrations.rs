use std::collections::BTreeMap;

use nanatype_bridge::Sink;

use super::*;
use crate::ui::LinkStatus;

/// Width of the hotkey column of the hotkey mapping table.
pub(super) const VTS_SELECT_W: f32 = field::MD;

/// An avatar app whose hotkeys `[expr=...]` markers press: VTube Studio or
/// NanaLive. Both map markers to hotkeys the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AvatarApp {
    Vts,
    NanaLive,
}

impl AvatarApp {
    fn sink(self) -> Sink {
        match self {
            Self::Vts => Sink::Vts,
            Self::NanaLive => Sink::NanaLive,
        }
    }

    fn expressions(self, s: &Settings) -> &BTreeMap<String, String> {
        match self {
            Self::Vts => &s.integrations.vts.expressions,
            Self::NanaLive => &s.integrations.nanalive.expressions,
        }
    }

    fn expressions_mut(self, s: &mut Settings) -> &mut BTreeMap<String, String> {
        match self {
            Self::Vts => &mut s.integrations.vts.expressions,
            Self::NanaLive => &mut s.integrations.nanalive.expressions,
        }
    }

    fn has_token(self, s: &Settings) -> bool {
        match self {
            Self::Vts => s.integrations.vts.token.is_some(),
            Self::NanaLive => s.integrations.nanalive.token.is_some(),
        }
    }

    fn link(self, l: &LinkStatus) -> &LinkState {
        match self {
            Self::Vts => &l.vts,
            Self::NanaLive => &l.nanalive,
        }
    }

    fn hotkeys(self, l: &LinkStatus) -> &[(String, String)] {
        match self {
            Self::Vts => &l.vts_hotkeys,
            Self::NanaLive => &l.nanalive_hotkeys,
        }
    }

    /// The app's own wording where it differs: the hotkey column, and what
    /// an empty table says.
    fn keys(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Vts => (
                "int-vts-map-hotkey",
                "empty-vts-hotkeys",
                "int-vts-map-empty",
            ),
            Self::NanaLive => (
                "int-nanalive-map-hotkey",
                "empty-nanalive-hotkeys",
                "int-nanalive-map-empty",
            ),
        }
    }
}

/// One marker's row: its chip, then the hotkey it presses ("Auto" lets the
/// bridge match the hotkey of the same name).
pub(super) fn vts_map_row(ui: Ui, app: AvatarApp, key: String, options: Vec<SelectOption>) -> Row {
    let current = {
        let key = key.clone();
        move || {
            ui.settings
                .with(|s| app.expressions(s).get(&key).cloned())
                .unwrap_or_default()
        }
    };
    let start = current();
    let set_key = key.clone();
    Row::inset(
        widget(
            Stack::bar(0.0)
                .gap_step(gap::step::GROUP)
                .padding_step(inset::step::CARD, inset::step::ROW_Y)
                .align(AlignSpec::Center),
        )
        .children((
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .grow(1.0)
                    .shrink(1.0)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
            )
            .children((
                crate::ui::kit::mono_tag(format!("[expr={key}]")),
                widget(IconGlyph::new(ti::ARROW_RIGHT).size(icon::SM).decorative()),
            )),
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(VTS_SELECT_W))
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children(
                widget(
                    Select::new(Some(start))
                        .options(options)
                        .size(ControlSize::Small),
                )
                .bind(move |s: &mut Select| {
                    let v: Arc<str> = current().into();
                    if s.value.as_ref() != Some(&v) {
                        s.value = Some(v);
                    }
                })
                .on_cx(move |_, e: &SelectChanged, cx| {
                    let (k, id) = (set_key.clone(), e.value.to_string());
                    cx.dispatch_program_all(edit(move |s| {
                        let map = app.expressions_mut(s);
                        if id.is_empty() {
                            map.remove(&k);
                        } else {
                            map.insert(k, id);
                        }
                    }))
                }),
            ),
        )),
    )
}

/// Expression markers mapped to the avatar app's hotkeys: access first,
/// then a two-column table of every marker the model's hotkeys (or a saved
/// mapping) give.
pub(super) fn vts_mapping(ui: Ui, app: AvatarApp) -> Row {
    let sink = app.sink();
    let (hotkey_key, empty_key, map_empty_key) = app.keys();
    let authorized = move || {
        ui.settings.with(|s| app.has_token(s))
            && ui.links.with(|s| matches!(app.link(s), LinkState::Connected(_)))
    };
    let header = widget(
        Stack::bar(0.0)
            .gap_step(gap::step::GROUP)
            .padding_step(inset::step::CARD, inset::step::ROW_Y)
            .align(AlignSpec::Center),
    )
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::HAIR)
                .grow(1.0)
                .shrink(1.0)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children(subheading(ui, "int-vts-map")),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((
            widget(
                StatusBadge::new(ui.now_t("int-vts-authorized"), StatusTone::Success).compact(true),
            )
            .visible(authorized),
            // With nothing listed, the empty state below carries the button.
            widget(Stack::row(0.0))
                .visible(move || {
                    !authorized()
                        && (ui.links.with(|s| !app.hotkeys(s).is_empty())
                            || ui.settings.with(|s| !app.expressions(s).is_empty()))
                })
                .children(button(ui, "int-vts-authorize", move || {
                    Msg::AvatarAuthorize(sink)
                })),
            widget(
                IconButton::new(ti::REFRESH, ui.now_t("int-vts-refresh"))
                    .size(ControlSize::Small)
                    .with_tooltip(ui.now_t("int-vts-refresh")),
            )
            .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(Msg::AvatarRefresh(sink))),
        )),
    ));
    let table = dynamic(
        move || {
            let (hotkeys, connected) = ui.links.with(|s| {
                (
                    app.hotkeys(s).to_vec(),
                    matches!(app.link(s), LinkState::Connected(_)),
                )
            });
            let mapped = ui.settings.with(|s| {
                app.expressions(s)
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect::<Vec<_>>()
            });
            (hotkeys, connected, mapped)
        },
        move |(hotkeys, connected, mapped)| {
            let mut markers: Vec<String> = Vec::new();
            let names = hotkeys.iter().map(|(_, n)| nanatype_bridge::mapping_key(n));
            for key in names.chain(mapped.iter().map(|(k, _)| k.clone())) {
                if !key.is_empty() && !markers.contains(&key) {
                    markers.push(key);
                }
            }
            if markers.is_empty() {
                return if *connected {
                    block(hint(ui.now_t(empty_key)))
                } else {
                    empty_row(
                        ui,
                        map_empty_key,
                        button(ui, "int-vts-authorize", move || Msg::AvatarAuthorize(sink)),
                    )
                };
            }
            let mut options = vec![SelectOption::new("", ui.now_t("int-vts-map-auto"))];
            options.extend(
                hotkeys
                    .iter()
                    .map(|(id, name)| SelectOption::new(id.clone(), name.clone())),
            );
            for (_, id) in mapped {
                if !hotkeys.iter().any(|(h, _)| h == id) {
                    options.push(SelectOption::new(id.clone(), id.clone()));
                }
            }
            let caption = |key: &str| {
                Type::Overline.view(ui.now_t(key))
            };
            let head = widget(
                Stack::bar(0.0)
                    .gap_step(gap::step::GROUP)
                    .padding_step(inset::step::CARD, inset::step::TIGHT)
                    .align(AlignSpec::Center),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .grow(1.0)
                        .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                )
                .children(caption("int-vts-map-expression")),
                widget(
                    Stack::row(0.0)
                        .width(LengthSpec::Px(VTS_SELECT_W))
                        .with_layout(|l| l.flex_shrink = Some(0.0)),
                )
                .children(caption(hotkey_key)),
            ));
            let rows: Vec<Row> = markers
                .into_iter()
                .map(|key| vts_map_row(ui, app, key, options.clone()))
                .collect();
            Row::inset(widget(Stack::column(0.0)).children((head, divided(rows))))
        },
    );
    Row::inset(
        widget(Stack::column(0.0)).children((header, crate::ui::kit::divider(), table)),
    )
}

/// The reset choices shared by VTube Studio and NanaLive.
fn reset_options(ui: Ui) -> Vec<(String, String)> {
    select_keys(
        ui,
        &[
            ("line_end", "int-vts-reset-line-end"),
            ("next_line", "int-vts-reset-next-line"),
            ("off", "int-vts-reset-off"),
        ],
    )
}

/// NanaLive: its port, the hotkey mapping, lip sync and resets.
fn nanalive_section(ui: Ui) -> AnyView {
    toggled_section(
        ui,
        "",
        row_status(
            ui,
            "int-nanalive",
            Some("int-nanalive-hint"),
            link_badge(ui, |s| &s.nanalive),
            switch(
                ui,
                |s| s.integrations.nanalive.enabled,
                |s, v| s.integrations.nanalive.enabled = v,
            ),
        ),
        |s| s.integrations.nanalive.enabled,
        vec![
            row(
                ui,
                "int-vts-port",
                None,
                port(
                    ui,
                    |s| s.integrations.nanalive.port,
                    |s, v| s.integrations.nanalive.port = v,
                ),
            ),
            vts_mapping(ui, AvatarApp::NanaLive),
            toggle_row!(ui, "int-vts-lipsync", integrations.nanalive.lip_sync),
            row(
                ui,
                "int-vts-mouth-param",
                Some("int-nanalive-mouth-param-hint"),
                text(
                    ui,
                    "ParamMouthOpenY".into(),
                    field::SM,
                    |s| s.integrations.nanalive.mouth_param.clone(),
                    |s, v| s.integrations.nanalive.mouth_param = v,
                ),
            ),
            row(
                ui,
                "int-vts-mouth-amp",
                None,
                slider(
                    ui,
                    (0.1, 1.0, 0.05),
                    "",
                    |s| f64::from(s.integrations.nanalive.mouth_amp),
                    |s, v| s.integrations.nanalive.mouth_amp = v as f32,
                ),
            ),
            row(
                ui,
                "int-vts-reset",
                None,
                select(
                    ui,
                    reset_options(ui),
                    |s| s.integrations.nanalive.reset_expressions.key().into(),
                    |s, v| {
                        s.integrations.nanalive.reset_expressions =
                            VtsReset::from_key(v).unwrap_or_default()
                    },
                ),
            ),
        ],
    )
}

pub(super) fn integrations(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
            toggled_section(
                ui,
                "",
                row_status(
                    ui,
                    "int-vts",
                    Some("int-vts-hint"),
                    link_badge(ui, |s| &s.vts),
                    switch(
                        ui,
                        |s| s.integrations.vts.enabled,
                        |s, v| s.integrations.vts.enabled = v,
                    ),
                ),
                |s| s.integrations.vts.enabled,
                vec![
                    row(
                        ui,
                        "int-vts-port",
                        None,
                        port(
                            ui,
                            |s| s.integrations.vts.port,
                            |s, v| s.integrations.vts.port = v,
                        ),
                    ),
                    vts_mapping(ui, AvatarApp::Vts),
                    toggle_row!(ui, "int-vts-lipsync", integrations.vts.lip_sync),
                    row(
                        ui,
                        "int-vts-mouth-param",
                        None,
                        text(
                            ui,
                            "MouthOpen".into(),
                            field::SM,
                            |s| s.integrations.vts.mouth_param.clone(),
                            |s, v| s.integrations.vts.mouth_param = v,
                        ),
                    ),
                    row(
                        ui,
                        "int-vts-mouth-amp",
                        None,
                        slider(
                            ui,
                            (0.1, 1.0, 0.05),
                            "",
                            |s| f64::from(s.integrations.vts.mouth_amp),
                            |s, v| s.integrations.vts.mouth_amp = v as f32,
                        ),
                    ),
                    row(
                        ui,
                        "int-vts-reset",
                        None,
                        select(
                            ui,
                            reset_options(ui),
                            |s| s.integrations.vts.reset_expressions.key().into(),
                            |s, v| {
                                s.integrations.vts.reset_expressions =
                                    VtsReset::from_key(v).unwrap_or_default()
                            },
                        ),
                    ),
                ],
            ),
            nanalive_section(ui),
    ))
}

pub(super) fn integrations_advanced(ui: Ui) -> AnyView {
    crate::ui::kit::sections((
            toggled_section(
                ui,
                "",
                row_status(
                    ui,
                    "int-osc",
                    Some("int-osc-hint"),
                    link_badge(ui, |s| &s.osc),
                    switch(
                        ui,
                        |s| s.integrations.osc.enabled,
                        |s, v| s.integrations.osc.enabled = v,
                    ),
                ),
                |s| s.integrations.osc.enabled,
                vec![
                    row(
                        ui,
                        "int-osc-host",
                        None,
                        address(
                            ui,
                            (
                                |s| s.integrations.osc.host.clone(),
                                |s, v| s.integrations.osc.host = v,
                            ),
                            (
                                |s| s.integrations.osc.port,
                                |s, v| s.integrations.osc.port = v,
                            ),
                        ),
                    ),
                    row(
                        ui,
                        "int-osc-prefix",
                        None,
                        code_text(
                            ui,
                            "/nanatype".into(),
                            field::SM,
                            |s| s.integrations.osc.prefix.clone(),
                            |s, v| s.integrations.osc.prefix = v,
                        ),
                    ),
                ],
            ),
            toggled_section(
                ui,
                "",
                row_status(
                    ui,
                    "int-ws",
                    Some("int-ws-hint"),
                    link_badge(ui, |s| &s.ws),
                    switch(
                        ui,
                        |s| s.integrations.websocket.enabled,
                        |s, v| s.integrations.websocket.enabled = v,
                    ),
                ),
                |s| s.integrations.websocket.enabled,
                vec![row(
                    ui,
                    "int-ws-port",
                    None,
                    port(
                        ui,
                        |s| s.integrations.websocket.port,
                        |s, v| {
                            // Below 1024 needs admin rights; keep the last good port.
                            if v >= 1024 {
                                s.integrations.websocket.port = v;
                            }
                        },
                    ),
                )],
            ),
    ))
}
