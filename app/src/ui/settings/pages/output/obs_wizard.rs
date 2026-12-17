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
            "obs-scene-profiles",
            Some("obs-scene-profiles-hint"),
            add_scene_profile(ui),
        ),
        scene_profiles(ui),
    ]
}

/// "Add a rule": the scene on air now (else OBS's first) and the profile in
/// use (else the first). Off until there are profiles to switch to.
fn add_scene_profile(ui: Ui) -> AnyView {
    let reason = dynamic(
        move || {
            let _ = ui.chrome.locale.get();
            let no_profiles = ui.settings_ui.backup.with(|b| b.profiles.is_empty());
            let no_scenes = ui.status.obs.with(|o| o.scenes.is_empty());
            match (no_profiles, no_scenes) {
                (true, _) => Some("obs-scene-rule-need-profile"),
                (false, true) => Some("obs-scene-rule-need-obs"),
                (false, false) => None,
            }
        },
        move |key| {
            key.map(|k| hint(ui.now_t(k)))
                .unwrap_or_else(|| widget(Stack::row(0.0)).into_any())
        },
    );
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::End),
    )
    .children((
        widget(
            Button::new(ui.now_t("obs-scene-profile-add"))
                .icon(ti::PLUS)
                .size(ControlSize::Small),
        )
        .bind(move |b: &mut Button| {
            let none = ui.settings_ui.backup.with(|b| b.profiles.is_empty())
                || ui.status.obs.with(|o| o.scenes.is_empty());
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
            let first = ui
                .settings_ui
                .backup
                .with_untracked(|b| b.profiles.first().map(|(id, _)| id.clone()));
            let profile = ui
                .chrome
                .settings
                .with_untracked(|s| s.general.profile.clone())
                .or(first);
            if let Some(profile) = profile {
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::AddObsSceneProfile {
                    scene,
                    profile,
                }));
            }
        }),
        reason,
    ))
    .into_any()
}

/// The rules, one line each: scene → profile, and a way to drop it. A scene
/// OBS no longer lists, or a profile since deleted, still shows (marked) so
/// the rule can be fixed rather than silently lost.
fn scene_profiles(ui: Ui) -> Row {
    let rules = move || {
        ui.chrome
            .settings
            .with(|s| s.output.obs.scene_profiles.len())
    };
    Row::inset(dynamic(
        move || {
            (
                rules(),
                ui.status.obs.with(|o| o.scenes.clone()),
                ui.settings_ui.backup.with(|b| b.profiles.clone()),
                ui.chrome.locale.get(),
            )
        },
        move |(count, scenes, profiles, locale)| {
            let lines: Vec<AnyView> = (0..*count)
                .map(|i| scene_profile_line(ui, i, scenes, profiles, *locale))
                .collect();
            widget(Stack::column(0.0).padding_step(inset::step::CARD, inset::step::ROW_Y))
                .visible(move || rules() > 0)
                .children(widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children(lines))
                .into_any()
        },
    ))
}

fn scene_profile_line(
    ui: Ui,
    i: usize,
    scenes: &[String],
    profiles: &[(String, String)],
    locale: Locale,
) -> AnyView {
    let rule = ui
        .chrome
        .settings
        .with_untracked(|s| s.output.obs.scene_profiles.get(i).cloned())
        .unwrap_or_default();
    let mut scene_options: Vec<(String, String)> =
        scenes.iter().map(|n| (n.clone(), n.clone())).collect();
    if !scenes.contains(&rule.scene) {
        let label = if rule.scene.is_empty() {
            I18N.tr_in(locale, "obs-scene-profile-pick", &[])
        } else if scenes.is_empty() {
            rule.scene.clone()
        } else {
            I18N.tr_in(
                locale,
                "obs-scene-profile-missing-scene",
                &[("name", rule.scene.as_str().into())],
            )
        };
        scene_options.insert(0, (rule.scene.clone(), label));
    }
    let mut profile_options: Vec<(String, String)> = profiles.to_vec();
    if !profiles.iter().any(|(id, _)| *id == rule.profile) {
        profile_options.insert(
            0,
            (
                rule.profile.clone(),
                I18N.tr_in(locale, "obs-scene-profile-missing-profile", &[]),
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
                    .scene_profiles
                    .get(i)
                    .map(|r| r.scene.clone())
                    .unwrap_or_default()
            },
            move |v| SettingsMsg::SetObsSceneProfileScene {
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
            profile_options,
            move |s| {
                s.output
                    .obs
                    .scene_profiles
                    .get(i)
                    .map(|r| r.profile.clone())
                    .unwrap_or_default()
            },
            move |v| SettingsMsg::SetObsSceneProfileProfile {
                index: i,
                profile: v.to_owned(),
            },
        ),
        icon_action(ui, "obs-scene-profile-remove", ti::TRASH, move || {
            Msg::Settings(SettingsMsg::RemoveObsSceneProfile(i))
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
    let profiles_row = fields.pop();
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
    if let Some(profiles_row) = profiles_row {
        rows.push(shown_if(profiles_row, move || {
            ui.chrome
                .settings
                .with(|s| enabled(s) && !s.output.obs.scene_profiles.is_empty())
        }));
    }
    section_with(ui, "output-obs-link", rows)
}
