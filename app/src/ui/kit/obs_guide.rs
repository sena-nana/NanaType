//! OBS / Spout2 / Syphon setup guide for Settings → Output.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, signal, widget};
use nana_ui::runtime::{Activate, Button, Stack, Text};
use nana_ui_core::{
    AlignSpec, ControlSize, JustifySpec, LengthSpec, RadiusTier, SemanticColorMix,
    SemanticColorRole,
};

use super::hint;
use super::tokens::{Type, gap, inset};
use crate::msg::{Msg, SettingsMsg};
use crate::ui::Ui;
use crate::windows::OverlayId;

/// Diameter of a numbered step circle in the Settings OBS setup wizard.
const STEP_DOT: f32 = 22.0;

/// Rendering mode for [`obs_spout_guide`].
pub enum ObsGuideMode {
    /// Full numbered steps + fallback capture drawer for Settings → Output.
    WizardSteps {
        sender_tag: AnyView,
        output_badge: AnyView,
        other_capture_action: AnyView,
    },
}

/// A numbered step: an accented circle with `n`, followed by `body`.
pub fn obs_guide_step(n: u8, body: impl IntoView) -> AnyView {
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

fn step_text(ui: Ui, key: &str) -> AnyView {
    let mut text = Text::new(ui.now_t(key))
        .style(Type::Body.style())
        .color(SemanticColorRole::Text);
    let l = Arc::make_mut(&mut text.style.layout);
    l.min_width = Some(LengthSpec::Px(0.0));
    l.flex_shrink = Some(1.0);
    widget(text).into_any()
}

/// Shared Spout2 / Syphon OBS capture guide.
pub fn obs_spout_guide(ui: Ui, mode: ObsGuideMode) -> AnyView {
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

    match mode {
        ObsGuideMode::WizardSteps {
            sender_tag,
            output_badge,
            other_capture_action,
        } => {
            let enable = obs_guide_step(
                1,
                (
                    step_text(ui, step_key),
                    widget(
                        Button::new(ui.now_t(enable_key))
                            .size(ControlSize::Small)
                            .kind(ButtonKind::Primary),
                    )
                    .bind(move |b: &mut Button| {
                        let enabled = ui.chrome.settings.with(|s| s.output.display.enabled);
                        b.label = ui.now_t(if enabled { enabled_key } else { enable_key });
                        b.disabled = enabled;
                    })
                    .on_cx(|_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOutputEnabled {
                            target: OverlayId::Display,
                            enabled: true,
                        }));
                    }),
                    output_badge,
                ),
            );
            let alpha_step = dynamic(
                move || {
                    (
                        ui.chrome.locale.get(),
                        ui.chrome.settings.with(|s| s.output.display.straight_alpha),
                    )
                },
                move |(_, straight)| {
                    let key = if *straight {
                        "output-obs-step-alpha-straight"
                    } else {
                        "output-obs-step-alpha"
                    };
                    let mut text = Type::Body.text(ui.now_t(key));
                    super::wrap_anywhere(&mut text.style);
                    widget(text).into_any()
                },
            );
            let steps: Vec<AnyView> = if cfg!(windows) {
                vec![
                    enable,
                    obs_guide_step(
                        2,
                        (
                            step_text(ui, "output-obs-step-plugin"),
                            crate::ui::settings::spout_plugin(ui),
                        ),
                    ),
                    obs_guide_step(3, (step_text(ui, "output-obs-step-source"), sender_tag)),
                    obs_guide_step(4, alpha_step),
                ]
            } else if mac {
                vec![
                    enable,
                    obs_guide_step(2, step_text(ui, "output-obs-step-syphon")),
                    obs_guide_step(
                        3,
                        (step_text(ui, "output-obs-step-syphon-source"), sender_tag),
                    ),
                    obs_guide_step(4, alpha_step),
                ]
            } else {
                let _ = sender_tag;
                vec![hint(ui.now_t("output-spout-unsupported"))]
            };
            let other_open = signal(!(cfg!(windows) || mac));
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
                    hint(ui.now_t(if mac {
                        "output-obs-mac"
                    } else {
                        "output-obs-window"
                    })),
                    other_capture_action,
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
    }
}
