use nana_ui::runtime::{TextInput, TextSubmitted};

use crate::msg::ObsMsg;

use super::super::*;
use super::spout::sender_tag_for;

/// [`obs_steps`] as the Output page's row. (The sample line is the page
/// header's.)
pub(super) fn obs_guide(ui: Ui) -> Row {
    Row::inset(
        widget(
            Stack::column(0.0)
                .padding_step(inset::step::CARD, inset::step::ROW_Y)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children(obs_steps(ui)),
    )
}

/// The display's sender name, live, with a button that copies it.
fn sender_tag(ui: Ui) -> AnyView {
    sender_tag_for(ui, crate::windows::OverlayId::Display)
}

/// Getting the display into OBS: turn its Spout2 (Syphon) sender on before
/// selecting its live name, other capture methods folded under one line.
/// The sender is the display's own output, apart from its window.
fn obs_steps(ui: Ui) -> AnyView {
    crate::ui::kit::obs_spout_guide(
        ui,
        crate::ui::kit::ObsGuideMode::WizardSteps {
            sender_tag: sender_tag(ui),
            output_badge: output_badge(ui, |s| s.get(&crate::windows::OverlayId::Display)),
            other_capture_action: button(ui, "output-obs-open-windows-page", move || {
                crate::ui::settings::SettingsAnchor::WINDOW_CAPTURE.open(ui)
            }),
        },
    )
}

/// The obs-websocket password: kept in the system's secret store, never in
/// the settings file; once saved it shows as saved, with a way to forget it.
pub(in crate::ui::settings::pages) fn obs_password_field(ui: Ui) -> AnyView {
    let draft = signal(String::new());
    let save = move || {
        let password = draft.get_untracked();
        draft.set(String::new());
        Msg::Obs(ObsMsg::Password(password))
    };
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .wrap(true)
            .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
    )
    .children((
        widget(Stack::row(0.0).width(LengthSpec::Px(field::SM))).children(
            widget(
                crate::ui::kit::text_input("")
                    .secure(true)
                    .placeholder(ui.now_t("obs-password-placeholder"))
                    .size(ControlSize::Small),
            )
            .bind(move |input: &mut TextInput| {
                let text = draft.get();
                if input.state.value.as_ref() != text.as_str() {
                    input.state.replace_value(text);
                }
            })
            .on(move |e: &TextChanged| draft.set(e.value.chars().take(256).collect()))
            .on_cx(move |_, _: &TextSubmitted, cx| {
                if !draft.with_untracked(|d| d.trim().is_empty()) {
                    cx.dispatch_program_all(save());
                }
            }),
        ),
        widget(
            Button::new(ui.now_t("obs-password-save"))
                .kind(nana_ui::ButtonKind::Primary)
                .size(ControlSize::Small),
        )
        .bind(move |b: &mut Button| {
            b.disabled = draft.with(|d| d.trim().is_empty());
        })
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(save())),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center),
        )
        .visible(move || ui.status.obs.get().password_saved)
        .children((
            widget(
                Text::new(ui.now_t("obs-password-saved"))
                    .style(Type::Small.style())
                    .color(SemanticColorRole::Muted),
            ),
            icon_action(ui, "obs-password-clear", ti::ERASER, || {
                Msg::Obs(ObsMsg::Password(String::new()))
            }),
        )),
    ))
    .into_any()
}

/// Where the obs-websocket server is, and its password.
fn obs_link_fields(ui: Ui) -> Vec<Row> {
    vec![
        row(ui, "obs-address", None, obs_address(ui)),
        row(
            ui,
            "obs-password",
            Some("obs-password-hint"),
            obs_password_field(ui),
        ),
        row(
            ui,
            "obs-captions",
            Some("obs-captions-hint"),
            switch(ui, |s| s.output.obs.captions, SettingsMsg::SetObsCaptions),
        ),
        row(
            ui,
            "obs-scene-rules",
            Some("obs-scene-rules-hint"),
            add_scene_rule(ui),
        ),
        scene_rules(ui),
    ]
}

/// Every character, as `(id, name)`, for the rules' pickers.
fn character_options(ui: Ui, s: &Settings) -> Vec<(String, String)> {
    s.general
        .characters
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.clone(), crate::ui::character_name(ui, i, c)))
        .collect()
}

/// "Add a rule": the scene on air now (else OBS's first) and the active
/// character. Off until OBS has listed its scenes.
fn add_scene_rule(ui: Ui) -> AnyView {
    let reason = dynamic(
        move || {
            let _ = ui.chrome.locale.get();
            ui.status.obs.with(|o| o.scenes.is_empty())
        },
        move |no_scenes| {
            if *no_scenes {
                hint(ui.now_t("obs-scene-rule-need-obs"))
            } else {
                widget(Stack::row(0.0)).into_any()
            }
        },
    );
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::End),
    )
    .children((
        widget(
            Button::new(ui.now_t("obs-scene-rule-add"))
                .icon(ti::PLUS)
                .size(ControlSize::Small),
        )
        .bind(move |b: &mut Button| {
            let none = ui.status.obs.with(|o| o.scenes.is_empty());
            if b.disabled != none {
                b.disabled = none;
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            let obs = ui.status.obs.get_untracked();
            let scene = obs
                .scene
                .as_ref()
                .map(|s| s.name.clone())
                .or_else(|| obs.scenes.first().cloned())
                .unwrap_or_default();
            let character = ui
                .chrome
                .settings
                .with_untracked(|s| s.general.active_character().id);
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddObsSceneRule {
                scene,
                character,
            }));
        }),
        reason,
    ))
    .into_any()
}

/// The rules, one line each: scene → character, and a way to drop it. A
/// scene OBS no longer lists, or a character since deleted, still shows
/// (marked) so the rule can be fixed rather than silently lost.
fn scene_rules(ui: Ui) -> Row {
    let rules = move || {
        ui.chrome
            .settings
            .with(|s| s.output.obs.scene_characters.len())
    };
    Row::inset(dynamic(
        move || {
            (
                rules(),
                ui.status.obs.with(|o| o.scenes.clone()),
                ui.chrome.settings.with(|s| character_options(ui, s)),
                ui.chrome.locale.get(),
            )
        },
        move |(count, scenes, characters, locale)| {
            let lines: Vec<AnyView> = (0..*count)
                .map(|i| scene_rule_line(ui, i, scenes, characters, *locale))
                .collect();
            widget(Stack::column(0.0).padding_step(inset::step::CARD, inset::step::ROW_Y))
                .visible(move || rules() > 0)
                .children(widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children(lines))
                .into_any()
        },
    ))
}

fn scene_rule_line(
    ui: Ui,
    i: usize,
    scenes: &[String],
    characters: &[(String, String)],
    locale: Locale,
) -> AnyView {
    let rule = ui
        .chrome
        .settings
        .with_untracked(|s| s.output.obs.scene_characters.get(i).cloned())
        .unwrap_or_default();
    let mut scene_options: Vec<(String, String)> =
        scenes.iter().map(|n| (n.clone(), n.clone())).collect();
    if !scenes.contains(&rule.scene) {
        let label = if rule.scene.is_empty() {
            I18N.tr_in(locale, "obs-scene-rule-pick", &[])
        } else if scenes.is_empty() {
            rule.scene.clone()
        } else {
            I18N.tr_in(
                locale,
                "obs-scene-rule-missing-scene",
                &[("name", rule.scene.as_str().into())],
            )
        };
        scene_options.insert(0, (rule.scene.clone(), label));
    }
    let mut character_options: Vec<(String, String)> = characters.to_vec();
    if !characters.iter().any(|(id, _)| *id == rule.character) {
        character_options.insert(
            0,
            (
                rule.character.clone(),
                I18N.tr_in(locale, "obs-scene-rule-missing-character", &[]),
            ),
        );
    }
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .wrap(true)
            .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
    )
    .children((
        select(
            ui,
            scene_options,
            move |s| {
                s.output
                    .obs
                    .scene_characters
                    .get(i)
                    .map(|r| r.scene.clone())
                    .unwrap_or_default()
            },
            move |v| SettingsMsg::SetObsSceneRuleScene {
                index: i,
                scene: v.to_owned(),
            },
        ),
        widget(
            IconGlyph::new(ti::ARROW_RIGHT)
                .size(icon::SM)
                .role(SemanticColorRole::Muted)
                .decorative(),
        ),
        select(
            ui,
            character_options,
            move |s| {
                s.output
                    .obs
                    .scene_characters
                    .get(i)
                    .map(|r| r.character.clone())
                    .unwrap_or_default()
            },
            move |v| SettingsMsg::SetObsSceneRuleCharacter {
                index: i,
                character: v.to_owned(),
            },
        ),
        icon_action(ui, "obs-scene-rule-remove", ti::TRASH, move || {
            Msg::Settings(SettingsMsg::RemoveObsSceneRule(i))
        }),
    ))
    .into_any()
}

/// The obs-websocket address, as `host : port`.
pub(in crate::ui::settings::pages) fn obs_address(ui: Ui) -> AnyView {
    address(
        ui,
        (|s| s.output.obs.host.clone(), SettingsMsg::SetObsHost),
        (|s| s.output.obs.port, SettingsMsg::SetObsPort),
    )
}

/// The obs-websocket link: on, where, and the password.
pub(super) fn obs_link(ui: Ui) -> AnyView {
    let mut fields = obs_link_fields(ui);
    let rules_row = fields.pop();
    let enabled = |s: &Settings| s.output.obs.enabled;
    let mut rows = vec![
        (
            anchor_row(
                "obs-link",
                Row::inset(row_status(
                    ui,
                    "obs-link",
                    Some("obs-link-hint"),
                    link_badge(ui, |s| &s.obs),
                    switch(ui, |s| s.output.obs.enabled, SettingsMsg::SetObsEnabled),
                )),
            ),
            None,
        ),
        when_on(ui, enabled, fields),
    ];
    if let Some(rules_row) = rules_row {
        rows.push(shown_if(rules_row, move || {
            ui.chrome
                .settings
                .with(|s| enabled(s) && !s.output.obs.scene_characters.is_empty())
        }));
    }
    section_with(ui, "output-obs-link", rows)
}
