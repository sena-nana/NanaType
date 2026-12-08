use nana_ui::runtime::{TextInput, TextSubmitted};

use crate::msg::ObsMsg;

use super::super::*;
use super::spout::spout_plugin;

/// A step number's circle.
const STEP_DOT: f32 = 22.0;

/// A numbered step: a numbered accent circle, then what to do.
pub(in crate::ui::settings::pages) fn step(n: u8, body: impl IntoView) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(STEP_DOT))
                .height(LengthSpec::Px(STEP_DOT))
                .align(AlignSpec::Center)
                .justify(JustifySpec::Center)
                .radius(RadiusTier::Full)
                .surface_mix(SemanticColorMix::alpha(SemanticColorRole::Accent, 0.12))
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children(widget(
            Text::new(n.to_string())
                .style(Type::Overline.style())
                .color(SemanticColorRole::AccentOnSoft),
        )),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::CONTROL)
                .align(AlignSpec::Center)
                .wrap(true)
                .grow(1.0)
                .shrink(1.0)
                .with_layout(|l| {
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.row_gap = Some(LengthSpec::Px(gap::TIGHT));
                }),
        )
        .children(body),
    ))
    .into_any()
}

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

/// A step's words, in body text.
pub(in crate::ui::settings::pages) fn step_text(ui: Ui, key: &str) -> AnyView {
    let mut text = Text::new(ui.now_t(key))
        .style(Type::Body.style())
        .color(SemanticColorRole::Text);
    let l = Arc::make_mut(&mut text.style.layout);
    l.min_width = Some(LengthSpec::Px(0.0));
    l.flex_shrink = Some(1.0);
    widget(text).into_any()
}

/// The display's sender name, live, with a button that copies it.
fn sender_tag(ui: Ui) -> AnyView {
    widget(crate::ui::kit::tag_action_frame())
        .children((
            widget(Text::new(String::new()).style(Type::Small.mono())).bind(move |t: &mut Text| {
                let name = ui.settings.with(|s| s.output.display.name.clone());
                if t.value != name {
                    t.value = name;
                }
            }),
            widget(
                IconButton::new(ti::COPY, ui.now_t("output-spout-copy"))
                    .size(ControlSize::Small)
                    .with_tooltip(ui.now_t("output-spout-copy")),
            )
            .on_cx(move |_, _: &Activate, cx| {
                let name = ui
                    .settings
                    .with_untracked(|s| s.output.display.name.clone());
                cx.dispatch_program_all(Msg::CopyText(name))
            }),
        ))
        .into_any()
}

/// Getting the display into OBS: turn its Spout2 (Syphon) sender on before
/// selecting its live name, other capture methods folded under one line.
/// The sender is the display's own output, apart from its window.
fn obs_steps(ui: Ui) -> AnyView {
    let body = |key: &str| step_text(ui, key);
    let sender = sender_tag(ui);
    // Named for the sender it turns on, so it never reads as opening the
    // display window.
    let mac = cfg!(target_os = "macos");
    let (step_key, enable_key, enabled_key) = if mac {
        (
            "output-obs-step-enable-mac",
            "output-obs-enable-mac",
            "output-obs-enabled-mac",
        )
    } else {
        (
            "output-obs-step-enable",
            "output-obs-enable",
            "output-obs-enabled",
        )
    };
    let enable = || {
        step(
            1,
            (
                body(step_key),
                widget(
                    Button::new(ui.now_t(enable_key))
                        .size(ControlSize::Small)
                        .kind(ButtonKind::Primary),
                )
                .bind(move |b: &mut Button| {
                    let enabled = ui.settings.with(|s| s.output.display.enabled);
                    b.label = ui.now_t(if enabled { enabled_key } else { enable_key });
                    b.disabled = enabled;
                })
                .on_cx(|_, _: &Activate, cx| {
                    cx.dispatch_program_all(edit(|s| s.output.display.enabled = true));
                }),
                output_badge(ui, |s| s.get(WindowKind::Display)),
            ),
        )
    };
    let alpha_step = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| s.output.display.straight_alpha),
            )
        },
        move |(_, straight)| {
            let key = if *straight {
                "output-obs-step-alpha-straight"
            } else {
                "output-obs-step-alpha"
            };
            let mut text = Type::Body.text(ui.now_t(key));
            crate::ui::kit::wrap_anywhere(&mut text.style);
            widget(text).into_any()
        },
    );
    let steps: Vec<AnyView> = if cfg!(windows) {
        vec![
            enable(),
            step(2, (body("output-obs-step-plugin"), spout_plugin(ui))),
            step(3, (body("output-obs-step-source"), sender)),
            step(4, alpha_step),
        ]
    } else if cfg!(target_os = "macos") {
        vec![
            enable(),
            step(2, body("output-obs-step-syphon")),
            step(3, (body("output-obs-step-syphon-source"), sender)),
            step(4, alpha_step),
        ]
    } else {
        let _ = sender;
        vec![hint(ui.now_t("output-spout-unsupported"))]
    };
    let other_open = signal(!(cfg!(windows) || cfg!(target_os = "macos")));
    let other = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Start)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Button::new(ui.now_t("output-obs-other"))
                .kind(ButtonKind::Text)
                .size(ControlSize::Small)
                .icon(ti::CHEVRON_RIGHT),
        )
        .bind(move |b: &mut Button| {
            let icon = if other_open.get() {
                ti::CHEVRON_DOWN
            } else {
                ti::CHEVRON_RIGHT
            };
            if b.icon != Some(icon) {
                b.icon = Some(icon);
            }
        })
        .on(move |_: &Activate| other_open.set(!other_open.get_untracked())),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .with_layout(|l| l.padding_left = Some(LengthSpec::Px(inset::PANEL))),
        )
        .visible(move || other_open.get())
        .children((
            hint(ui.now_t(if cfg!(target_os = "macos") {
                "output-obs-mac"
            } else {
                "output-obs-window"
            })),
            button(ui, "output-obs-open-windows-page", || {
                Msg::Window(crate::msg::WindowMsg::SettingsTarget {
                    page: crate::ui::settings::Page::LookPlayback,
                    subtab: 3,
                    advanced: true,
                })
            }),
        )),
    ));
    widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((steps, other))
    .into_any()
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
            switch(
                ui,
                |s| s.output.obs.captions,
                |s, v| s.output.obs.captions = v,
            ),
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
            let _ = ui.locale.get();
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
            cx.dispatch_program_all(edit(move |s| {
                let Some(profile) = s.general.profile.clone().or(first) else {
                    return;
                };
                if s.output.obs.scene_profiles.len() < nanatype_settings::MAX_SCENE_PROFILES {
                    s.output
                        .obs
                        .scene_profiles
                        .push(nanatype_settings::SceneProfile { scene, profile });
                }
            }))
        }),
        reason,
    ))
    .into_any()
}

/// The rules, one line each: scene → profile, and a way to drop it. A scene
/// OBS no longer lists, or a profile since deleted, still shows (marked) so
/// the rule can be fixed rather than silently lost.
fn scene_profiles(ui: Ui) -> Row {
    let rules = move || ui.settings.with(|s| s.output.obs.scene_profiles.len());
    Row::inset(dynamic(
        move || {
            (
                rules(),
                ui.status.obs.with(|o| o.scenes.clone()),
                ui.settings_ui.backup.with(|b| b.profiles.clone()),
                ui.locale.get(),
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
            move |s, v| {
                if let Some(r) = s.output.obs.scene_profiles.get_mut(i) {
                    r.scene = v.to_owned();
                }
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
            move |s, v| {
                if let Some(r) = s.output.obs.scene_profiles.get_mut(i) {
                    r.profile = v.to_owned();
                }
            },
        ),
        icon_action(ui, "obs-scene-profile-remove", ti::TRASH, move || {
            edit(move |s| {
                if i < s.output.obs.scene_profiles.len() {
                    s.output.obs.scene_profiles.remove(i);
                }
            })
        }),
    ))
    .into_any()
}

/// The obs-websocket address, as `host : port`.
pub(in crate::ui::settings::pages) fn obs_address(ui: Ui) -> AnyView {
    address(
        ui,
        (|s| s.output.obs.host.clone(), |s, v| s.output.obs.host = v),
        (|s| s.output.obs.port, |s, v| s.output.obs.port = v),
    )
}

/// The obs-websocket link: on, where, and the password.
pub(super) fn obs_link(ui: Ui) -> AnyView {
    let mut fields = obs_link_fields(ui);
    let profiles_row = fields.pop();
    let enabled = |s: &Settings| s.output.obs.enabled;
    let mut rows = vec![
        (
            Row::inset(row_status(
                ui,
                "obs-link",
                Some("obs-link-hint"),
                link_badge(ui, |s| &s.obs),
                switch(
                    ui,
                    |s| s.output.obs.enabled,
                    |s, v| s.output.obs.enabled = v,
                ),
            )),
            None,
        ),
        when_on(ui, enabled, fields),
    ];
    if let Some(profiles_row) = profiles_row {
        rows.push(shown_if(profiles_row, move || {
            ui.settings
                .with(|s| enabled(s) && !s.output.obs.scene_profiles.is_empty())
        }));
    }
    section_with(ui, "output-obs-link", rows)
}
