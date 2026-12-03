//! In-window interactive 4-step Coach-Mark onboarding anchored directly inside
//! the Input Workbench, highlighting real controls without conflicting with
//! floating `WindowKind::InputPopup` panels.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{
    Activate, Button, IconGlyph, RichEditCommand, Select, SelectChanged, SelectOption, Stack,
    StatusBadge, Text,
};
use nana_ui::theme::space;
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, RadiusTier, SemanticColorRole, StatusTone};
use nanatype_i18n::Locale;
use nanatype_settings::{ONBOARDING_STEPS, Settings};

use super::{I18N, Ui};
use crate::msg::{EditorMsg, MarkupEdit, Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, Type, gap, icon, inset};
use crate::windows::WindowKind;

/// Accent highlight ring thickness drawn around the active coach-mark target.
pub(super) const COACH_RING: f32 = 2.0;
/// Compact language picker width inside the coach strip header.
const LANG_PICKER_W: f32 = 112.0;

/// Real Input Workbench control group highlighted during the active onboarding step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CoachTarget {
    /// Step 0: Type in the editor & press Enter / Send.
    Composer,
    /// Step 1: Click bottom `外观` capsule to set speaker name & pick skin.
    Appearance,
    /// Step 2: Click bottom `直播输出` or `窗口` capsule to enable OBS / Display window.
    Output,
    /// Step 3: Explore top authoring icons and bottom `弹幕` / `玩法指南`.
    ToolsAndMore,
}

/// Active target highlighted while onboarding is incomplete.
pub(super) fn active_target(ui: Ui) -> Option<CoachTarget> {
    if ui.settings.with(|s| s.general.onboarding_done) {
        return None;
    }
    Some(match ui.onboard_step.get() {
        0 => CoachTarget::Composer,
        1 => CoachTarget::Appearance,
        2 => CoachTarget::Output,
        _ => CoachTarget::ToolsAndMore,
    })
}

/// Whether `target` should currently show an onboarding highlight ring.
pub(super) fn is_target(ui: Ui, target: CoachTarget) -> bool {
    active_target(ui) == Some(target)
}

fn edit(f: impl FnOnce(&mut Settings) + Send + 'static) -> Msg {
    Msg::Edit(Box::new(f))
}

fn go_step(ui: Ui, n: u8) -> Msg {
    let clamped = n.min(ONBOARDING_STEPS.saturating_sub(1));
    ui.onboard_step.set(clamped);
    ui.input_popup.set(InputPopupPanel::None);
    edit(move |s| s.general.onboarding_step = clamped)
}

fn finish_onboarding(ui: Ui) -> Msg {
    ui.shader_preview.set(false);
    ui.onboard_step.set(0);
    ui.input_popup.set(InputPopupPanel::None);
    edit(|s| {
        s.general.onboarding_done = true;
        s.general.onboarding_step = 0;
    })
}

fn step_done_key(ui: Ui, step: u8) -> Option<&'static str> {
    let popup = ui.input_popup.get();
    let done = match step {
        0 => !ui.display.with(|d| d.empty),
        1 => {
            matches!(
                popup,
                InputPopupPanel::Appearance | InputPopupPanel::Character
            ) || ui.settings.with(|s| {
                s.skin.id != nanatype_theme::DEFAULT_SKIN
                    || !s.general.active_character().name.trim().is_empty()
            })
        }
        2 => {
            popup == InputPopupPanel::Output
                || ui.settings
                    .with(|s| s.output.display.enabled || s.overlays.display.visible)
        }
        _ => {
            matches!(
                popup,
                InputPopupPanel::Stickers
                    | InputPopupPanel::Phrases
                    | InputPopupPanel::Effects
                    | InputPopupPanel::Playbook
            ) || ui.input_chat_open.get()
        }
    };
    done.then_some(match step {
        0 => "onboard-done-typed",
        1 => "onboard-done-appearance",
        2 => "onboard-done-output",
        _ => "onboard-done-tools",
    })
}

fn step_meta(step: u8) -> (nana_ui::runtime::Icon, &'static str, &'static str) {
    match step {
        0 => (ti::ARROW_DOWN, "onboard-step-try", "onboard-cue-type-below"),
        1 => (ti::ARROW_DOWN, "onboard-step-appearance", "onboard-cue-appearance"),
        2 => (ti::ARROW_DOWN, "onboard-step-stream", "onboard-cue-output"),
        _ => (ti::SPARKLES, "onboard-step-tools", "onboard-cue-tools"),
    }
}

/// Compact in-input coach strip mounted above the toolbar while onboarding is active.
pub(super) fn coach_strip(ui: Ui) -> AnyView {
    dynamic(
        move || (ui.settings.with(|s| s.general.onboarding_done), ui.locale.get()),
        move |(done, _)| {
            if *done {
                widget(Stack::row(0.0)).key("input-onboarding-done").into_any()
            } else {
                strip_body(ui)
            }
        },
    )
    .into_any()
}

fn strip_body(ui: Ui) -> AnyView {
    widget(
        Stack::column(0.0)
            .surface(SemanticColorRole::Surface)
            .width(LengthSpec::Fill)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(0.0);
            }),
    )
    .key("input-onboarding")
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .padding_step(inset::step::BAR_X, inset::step::CHIP_Y)
                .width(LengthSpec::Fill),
        )
        .children((header_row(ui), coach_card(ui))),
        kit::rule(),
    ))
    .into_any()
}

fn header_row(ui: Ui) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .key("onboard-header")
    .children((
        widget(
            IconGlyph::new(ti::SPARKLES)
                .size(icon::SM)
                .role(SemanticColorRole::Accent)
                .decorative(),
        ),
        widget(Text::new(ui.now_t("onboard-welcome")).style(Type::Strong.style())),
        step_indicator(ui),
        kit::spacer(),
        language_picker(ui),
        widget(
            Button::new(ui.now_t("onboard-skip-guide"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("onboard-skip-button")
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(finish_onboarding(ui));
            cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None)));
        }),
    ))
    .into_any()
}

fn step_indicator(ui: Ui) -> AnyView {
    let dots: Vec<AnyView> = (0..ONBOARDING_STEPS)
        .map(|i| {
            widget(
                Stack::row(0.0)
                    .height(LengthSpec::Px(space::XS))
                    .radius(RadiusTier::Full),
            )
            .bind(move |s: &mut Stack| {
                let n = ui.onboard_step.get();
                let role = if i <= n {
                    SemanticColorRole::Accent
                } else {
                    SemanticColorRole::BorderStrong
                };
                let taken = std::mem::replace(s, Stack::row(0.0));
                *s = taken
                    .width(LengthSpec::Px(if i == n { space::XXXL } else { space::XS }))
                    .surface(role);
            })
            .into_any()
        })
        .collect();
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center),
    )
    .key("onboard-step-dots")
    .children(dots)
    .into_any()
}

fn language_options(ui: Ui) -> Vec<(String, String)> {
    let mut langs = vec![("system".to_owned(), ui.now_t("general-language-system"))];
    langs.extend(
        Locale::ALL
            .iter()
            .map(|l| (l.tag().to_owned(), l.native_name().to_owned())),
    );
    langs
}

fn language_picker(ui: Ui) -> AnyView {
    let opts: Vec<SelectOption> = language_options(ui)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    let current = ui
        .settings
        .with_untracked(|s| s.general.locale.clone().unwrap_or_else(|| "system".into()));
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        widget(
            IconGlyph::new(ti::WORLD)
                .size(icon::SM)
                .role(SemanticColorRole::Muted)
                .decorative(),
        ),
        widget(Stack::row(0.0).width(LengthSpec::Px(LANG_PICKER_W))).children(
            widget(
                Select::new(Some(current))
                    .options(opts)
                    .label(ui.now_t("onboard-language"))
                    .size(ControlSize::Small),
            )
            .key("onboard-language-select")
            .bind(move |s: &mut Select| {
                let v: Arc<str> = ui
                    .settings
                    .with(|x| x.general.locale.clone().unwrap_or_else(|| "system".into()))
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(|_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                cx.dispatch_program_all(edit(move |s| {
                    s.general.locale = (v != "system").then_some(v);
                }));
            }),
        ),
    ))
    .into_any()
}

fn coach_card(ui: Ui) -> AnyView {
    let info = dynamic(
        move || {
            let step = ui.onboard_step.get();
            (step, step_done_key(ui, step))
        },
        move |(step, done_key)| {
            let step = *step;
            let (glyph, title_key, cue_key) = step_meta(step);
            let title = format!("{}/{ONBOARDING_STEPS} · {}", step + 1, ui.now_t(title_key));
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::HAIR)
                    .with_layout(|l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                    }),
            )
            .key(format!("onboard-step-{step}"))
            .children((
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .align(AlignSpec::Center)
                        .wrap(true),
                )
                .children((
                    widget(
                        IconGlyph::new(glyph)
                            .size(icon::SM)
                            .role(SemanticColorRole::AccentOnSoft)
                            .decorative(),
                    ),
                    widget(
                        Text::new(title)
                            .style(Type::Strong.style())
                            .color(SemanticColorRole::AccentOnSoft),
                    ),
                    done_key.map(|k| {
                        widget(StatusBadge::new(ui.now_t(k), StatusTone::Success).compact(true))
                            .key("onboard-step-done-badge")
                    }),
                )),
                widget(
                    Text::new(ui.now_t(cue_key))
                        .style(Type::Caption.style())
                        .color(SemanticColorRole::Text),
                ),
            ))
            .into_any()
        },
    );

    let step_cta = dynamic(
        move || ui.onboard_step.get(),
        move |step| match *step {
            0 => widget(
                Button::new(ui.now_t("onboard-fill-sample"))
                    .icon(ti::WAND)
                    .icon_size(icon::SM)
                    .kind(ButtonKind::Subtle)
                    .size(ControlSize::Small),
            )
            .key("onboard-fill-sample-btn")
            .on_cx(move |_, _: &Activate, cx| {
                let sample = if I18N.has("onboard-sample-draft") {
                    ui.now_t("onboard-sample-draft")
                } else {
                    "大家好！欢迎来到直播间～".to_owned()
                };
                if ui.source_mode.get_untracked() {
                    cx.dispatch_program_all(Msg::Editor(EditorMsg::Markup(MarkupEdit::Insert(
                        sample,
                    ))));
                } else {
                    cx.dispatch_program_all(Msg::Editor(EditorMsg::Command(
                        RichEditCommand::InsertText(sample),
                    )));
                }
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(WindowKind::Input)));
            })
            .into_any(),
            step => {
                let (icon_glyph, label_key, panel) = match step {
                    1 => (
                        ti::PALETTE,
                        "onboard-open-appearance",
                        InputPopupPanel::Appearance,
                    ),
                    2 => (
                        ti::BROADCAST,
                        "onboard-open-output",
                        InputPopupPanel::Output,
                    ),
                    _ => (
                        ti::COMPASS,
                        "onboard-open-playbook",
                        InputPopupPanel::Playbook,
                    ),
                };
                widget(
                    Button::new(ui.now_t(label_key))
                        .icon(icon_glyph)
                        .icon_size(icon::SM)
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                )
                .key("onboard-open-target-btn")
                .on_cx(move |_, _: &Activate, cx| {
                    ui.input_popup.set(panel);
                    cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(panel)));
                })
                .into_any()
            }
        },
    );

    let back_btn = widget(
        Button::new(ui.now_t("onboard-back"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("onboard-back-button")
    .visible(move || ui.onboard_step.get() > 0)
    .on_cx(move |_, _: &Activate, cx| {
        let cur = ui.onboard_step.get_untracked();
        cx.dispatch_program_all(go_step(ui, cur.saturating_sub(1)));
        cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None)));
    });

    let next_btn = widget(
        Button::new(ui.now_t("onboard-next"))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("onboard-next-button")
    .bind(move |b: &mut Button| {
        let last = ui.onboard_step.get() + 1 >= ONBOARDING_STEPS;
        let label = ui.now_t(if last { "onboard-done" } else { "onboard-next" });
        if b.label != label {
            b.label = label;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        let cur = ui.onboard_step.get_untracked();
        if cur + 1 >= ONBOARDING_STEPS {
            cx.dispatch_program_all(finish_onboarding(ui));
            cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None)));
        } else {
            cx.dispatch_program_all(go_step(ui, cur + 1));
            cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(InputPopupPanel::None)));
        }
    });

    let actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((step_cta, back_btn, next_btn));

    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
            .surface(SemanticColorRole::AccentSoft)
            .border(SemanticColorRole::Accent, kit::HAIRLINE)
            .radius(RadiusTier::Md)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .key("onboard-coach-card")
    .children((info, actions))
    .into_any()
}
