//! Inline pure-vector SVG + borderless text 5-step onboarding stage
//! mounted above the composer inside the Input Workbench (`PointerEventsSpec::None`
//! pass-through containers around copy/arrows, `PointerEventsSpec::Auto` on interactive
//! language/skip/navigation controls).

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{
    Activate, Button, IconGlyph, RuntimeDocument, Select, SelectChanged, SelectOption, Stack, Text,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, ControlSize, LengthSpec, OverflowSpec,
    PointerEventsSpec, RadiusTier, SemanticColorRole, WhiteSpaceSpec,
};
use nanatype_settings::ONBOARDING_STEPS;

use super::Ui;
use crate::msg::{Msg, SettingsMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::theme::{Chrome, palette};
use crate::ui::kit::{self, Type, gap, icon};

/// Accent highlight ring thickness drawn around the active coach-mark target.
pub(super) const COACH_RING: f32 = 2.0;
/// Compact language picker width inside the onboarding header.
const LANG_PICKER_W: f32 = 104.0;
/// Onboarding step dot dimensions.
const STEP_DOT_SIZE: f32 = gap::TIGHT;
const STEP_DOT_ACTIVE_W: f32 = 16.0;
/// Width below which the header omits the welcome text so dots/language/skip fit on one row.
const COMPACT_HEADER_BELOW: f32 = 430.0;
/// Side margin and SVG arrow dimensions.
const OVERLAY_SIDE_INSET: f32 = 16.0;
const ARROW_SVG_W: f32 = 156.0;
const ARROW_SVG_H: f32 = 42.0;
/// How far left of the "+" the Cards step's arrow ends.
const CARDS_ARROW_GAP: f32 = 22.0;

/// Real Input Workbench control group highlighted during the active onboarding step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CoachTarget {
    /// Step 0: Type in the editor & press Enter / Send.
    Composer,
    /// Step 1: Click top-bar appearance capsule to pick skin & profile (or bottom-right speaker pill).
    Appearance,
    /// Step 2: Click top-bar output capsule to configure display window & OBS Spout2.
    Output,
    /// Step 3: The "+" atop the card stack over the composer adds lyrics,
    /// script or custom scene cards.
    Cards,
    /// Step 4: Explore composer authoring icons (stickers, phrases, effects, voice).
    ToolsAndMore,
}

/// Active target highlighted while onboarding is incomplete.
pub(super) fn active_target(ui: Ui) -> Option<CoachTarget> {
    if ui.chrome.settings.with(|s| s.general.onboarding_done) {
        return None;
    }
    Some(match ui.onboarding.step.get() {
        0 => CoachTarget::Composer,
        1 => CoachTarget::Appearance,
        2 => CoachTarget::Output,
        3 => CoachTarget::Cards,
        _ => CoachTarget::ToolsAndMore,
    })
}

/// Whether `target` should currently show an onboarding highlight ring.
pub(super) fn is_target(ui: Ui, target: CoachTarget) -> bool {
    active_target(ui) == Some(target)
}

/// Measure real layout horizontal centers of `[Appearance, Output, Cards, ToolsAndMore]`
/// relative to `onboard_stage_node` so hand-drawn SVG arrows point accurately at
/// any window width or platform chrome direction.
pub fn sync_anchors(ui: Ui, doc: &RuntimeDocument) {
    if ui
        .chrome
        .settings
        .with_untracked(|s| s.general.onboarding_done)
    {
        return;
    }
    let world = doc.context().world();
    let stage_left = ui
        .onboarding
        .stage_node
        .get_untracked()
        .and_then(|id| {
            world
                .presentation_input_bounds(id)
                .or_else(|| world.layout_box(id))
        })
        .filter(|b| b.width > 0.0)
        .map_or(OVERLAY_SIDE_INSET, |b| b.x);
    let measure = |nr: nana_ui::runtime::view::NodeRef| -> Option<f32> {
        let id = nr.get_untracked()?;
        let b = world
            .presentation_input_bounds(id)
            .or_else(|| world.layout_box(id))?;
        (b.width > 0.0).then_some(b.x + b.width / 2.0 - stage_left)
    };
    let next = [
        measure(ui.onboarding.anchor_appearance),
        measure(ui.onboarding.anchor_output),
        measure(ui.onboarding.anchor_cards),
        measure(ui.onboarding.anchor_tools),
    ];
    let prev = ui.onboarding.target_x.get_untracked();
    let changed = prev.into_iter().zip(next).any(|(a, b)| match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() > 1.0,
        (None, None) => false,
        _ => true,
    });
    if changed {
        ui.onboarding.target_x.set(next);
    }
}

fn go_step(n: u8) -> Msg {
    let clamped = n.min(ONBOARDING_STEPS.saturating_sub(1));
    Msg::Settings(SettingsMsg::SetOnboardingStep(clamped))
}

fn finish_onboarding() -> Msg {
    Msg::Settings(SettingsMsg::CompleteOnboarding)
}

fn step_meta(step: u8) -> (&'static str, &'static str) {
    match step {
        0 => ("onboard-step-try", "onboard-cue-type-below"),
        1 => ("onboard-step-appearance", "onboard-cue-appearance"),
        2 => ("onboard-step-stream", "onboard-cue-output"),
        3 => ("onboard-step-cards", "onboard-cue-cards"),
        _ => ("onboard-step-tools", "onboard-cue-tools"),
    }
}

fn hex(color: nana_ui::theme::SemanticColor) -> String {
    let c = crate::skin_theme::rgba8(color);
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// Pure-vector hand-drawn directional arrow pointing from the borderless guide copy
/// toward the real target control for each onboarding step (`resvg` loads no fonts, so
/// this SVG intentionally contains zero `<text>` nodes).
pub fn arrow_svg(step: u8, chrome: Chrome) -> String {
    let p = palette(chrome);
    let accent = hex(p.accent);
    let muted = hex(p.muted);

    // Coordinate space 156x42:
    // Step 0 (Composer): gentle arc curving downward-right toward the composer editor.
    // Step 1 (Appearance): upward-right arc pointing toward the titlebar Appearance capsule.
    // Step 2 (Output): upward-right steeper arc pointing toward the titlebar Output capsule.
    // Step 3 (Cards): rightward arc dipping toward the "+" atop the card stack.
    // Step 4 (ToolsAndMore): downward-left arc pointing toward the composer authoring icons.
    let (curve, head, dot_cx, dot_cy, spark_x, spark_y) = match step {
        0 => (
            "M 24 8 C 56 6, 90 14, 104 34",
            "M 96 29 L 105 36 L 108 24",
            20,
            8,
            126,
            18,
        ),
        1 => (
            "M 28 34 C 66 34, 102 24, 120 8",
            "M 110 10 L 122 6 L 122 18",
            24,
            34,
            92,
            12,
        ),
        2 => (
            "M 24 34 C 68 34, 96 22, 110 7",
            "M 101 10 L 112 5 L 113 17",
            20,
            34,
            134,
            16,
        ),
        3 => (
            "M 16 10 C 56 6, 104 12, 140 32",
            "M 128 32 L 141 33 L 136 21",
            12,
            10,
            100,
            30,
        ),
        _ => (
            "M 130 8 C 96 6, 56 14, 40 34",
            "M 36 23 L 39 36 L 49 29",
            134,
            8,
            66,
            24,
        ),
    };

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="312" height="84" viewBox="0 0 156 42" fill="none">
  <circle cx="{dot_cx}" cy="{dot_cy}" r="2.5" fill="{muted}" opacity="0.55"/>
  <path d="{curve}" stroke="{accent}" stroke-width="2.2" stroke-linecap="round" stroke-dasharray="4.5 3.5"/>
  <path d="{head}" stroke="{accent}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>
  <path d="M {spark_x} {spark_y} m -4 0 h 8 M {spark_x} {spark_y} m 0 -4 v 8" stroke="{accent}" stroke-width="1.4" stroke-linecap="round" opacity="0.7"/>
</svg>"##
    )
}

fn arrow_data_url(step: u8, chrome: Chrome) -> String {
    let svg = arrow_svg(step, chrome);
    format!(
        "data:image/svg+xml;base64,{}",
        crate::assets::base64(svg.as_bytes())
    )
}

fn overlay_suppressed(ui: Ui) -> bool {
    ui.input.popup.get().is_open() || ui.input.close_prompt_open.get()
}

/// Inline borderless SVG-arrow + copy onboarding stage mounted above the
/// composer inside the Input Workbench (keeps its outer flex slot height even
/// when temporarily suppressed by an open popover/dialog so the composer does not jump).
pub(super) fn inline_stage(ui: Ui) -> AnyView {
    dynamic(
        move || {
            (
                ui.chrome.settings.with(|s| s.general.onboarding_done),
                overlay_suppressed(ui),
                ui.chrome.locale.get(),
            )
        },
        move |(done, suppressed, _)| {
            if *done {
                widget(
                    Stack::row(0.0)
                        .with_layout(|l| l.pointer_events = Some(PointerEventsSpec::None)),
                )
                .key("input-onboarding-done")
                .into_any()
            } else if *suppressed {
                widget(Stack::fill_column(0.0).with_layout(|l| {
                    l.pointer_events = Some(PointerEventsSpec::None);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.min_height = Some(LengthSpec::Px(0.0));
                }))
                .key("input-onboarding-hidden")
                .into_any()
            } else {
                overlay_body(ui)
            }
        },
    )
    .into_any()
}

fn overlay_body(ui: Ui) -> AnyView {
    let top_header = header_row(ui);
    let step_content = dynamic(
        move || ui.onboarding.step.get(),
        move |step| step_layout(ui, *step),
    );

    widget(
        Stack::fill_column(0.0)
            .gap_step(gap::step::TIGHT)
            .padding_xy(OVERLAY_SIDE_INSET, gap::TIGHT)
            .with_layout(|l| {
                l.pointer_events = Some(PointerEventsSpec::None);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.overflow_x = OverflowSpec::Hidden;
                l.overflow_y = OverflowSpec::Hidden;
            }),
    )
    .key("input-onboarding")
    .children((
        top_header,
        widget(Stack::fill_column(0.0).with_layout(|l| {
            l.pointer_events = Some(PointerEventsSpec::None);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
        }))
        .node_ref(ui.onboarding.stage_node)
        .children(step_content),
    ))
    .into_any()
}

fn step_layout(ui: Ui, step: u8) -> AnyView {
    let points_up = matches!(step, 1 | 2);
    let arrow = arrow_view(ui, step);
    let copy = copy_block(ui, step);
    let actions = action_row(ui, step);

    let copy_and_actions = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill)
            .with_layout(move |l| {
                l.pointer_events = Some(PointerEventsSpec::None);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.align_items = if points_up {
                    AlignSpec::End
                } else {
                    AlignSpec::Start
                };
            }),
    )
    .children((copy, actions));

    let content = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill)
            .with_layout(|l| {
                l.pointer_events = Some(PointerEventsSpec::None);
                l.min_width = Some(LengthSpec::Px(0.0));
            }),
    )
    .children(if points_up {
        (arrow, copy_and_actions).into_any()
    } else {
        (copy_and_actions, arrow).into_any()
    });

    if points_up {
        content.into_any()
    } else {
        // Steps 0, 3 & 4 point downward toward the composer, the card stack
        // over its corner, or the toolbar just below this stage.
        let top_flex = widget(Stack::row(0.0).with_layout(|l| {
            l.flex_grow = Some(1.0);
            l.min_height = Some(LengthSpec::Px(0.0));
            l.pointer_events = Some(PointerEventsSpec::None);
        }));
        widget(Stack::fill_column(0.0).with_layout(|l| {
            l.pointer_events = Some(PointerEventsSpec::None);
            l.min_width = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
        }))
        .children((top_flex, content))
        .into_any()
    }
}

fn arrow_tip_x(step: u8) -> f32 {
    match step {
        0 => 105.0,
        1 => 122.0,
        2 => 112.0,
        3 => 141.0,
        _ => 39.0,
    }
}

fn arrow_left_pad(ui: Ui, step: u8, tracked: bool) -> f32 {
    let win_w = if tracked {
        ui.input.width.get()
    } else {
        ui.input.width.get_untracked()
    };
    let stage_w = (win_w - 2.0 * OVERLAY_SIDE_INSET).max(ARROW_SVG_W);
    let max_left = (stage_w - ARROW_SVG_W).max(0.0);
    let targets = if tracked {
        ui.onboarding.target_x.get()
    } else {
        ui.onboarding.target_x.get_untracked()
    };
    let target_x = match step {
        0 => stage_w * 0.36,
        1 => targets[0].unwrap_or((stage_w - 136.0).max(0.0)),
        2 => targets[1].unwrap_or((stage_w - 208.0).max(0.0)),
        // Short of the "+" itself, so the head points at it from its left.
        3 => targets[2].map_or((stage_w - 40.0).max(0.0), |x| x - CARDS_ARROW_GAP),
        _ => targets[3].unwrap_or(48.0),
    };
    (target_x - arrow_tip_x(step)).clamp(0.0, max_left)
}

fn arrow_view(ui: Ui, step: u8) -> AnyView {
    let initial_pad = arrow_left_pad(ui, step, false);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .with_layout(move |l| {
                l.flex_shrink = Some(0.0);
                l.pointer_events = Some(PointerEventsSpec::None);
                l.padding_left = Some(LengthSpec::Px(initial_pad));
            }),
    )
    .bind(move |row: &mut Stack| {
        let next_pad = Some(LengthSpec::Px(arrow_left_pad(ui, step, true)));
        let l = row.layout_mut();
        if l.padding_left != next_pad {
            l.padding_left = next_pad;
        }
    })
    .children(
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(ARROW_SVG_W))
                .height(LengthSpec::Px(ARROW_SVG_H))
                .with_layout(|l| {
                    l.flex_shrink = Some(0.0);
                    l.pointer_events = Some(PointerEventsSpec::None);
                }),
        )
        .key(format!("onboard-arrow-{step}"))
        .bind(move |box_: &mut Stack| {
            let url = arrow_data_url(
                step,
                Chrome {
                    dark: ui.chrome.chrome_dark.get(),
                    accent: ui.chrome.chrome_accent.get(),
                    high_contrast: ui.chrome.chrome_contrast.get(),
                },
            );
            let paint = &mut box_.layout_mut().paint;
            let changed = !matches!(
                paint.primary_background_image(),
                Some(BackgroundImage::Url { url: current, .. }) if *current == url
            );
            if changed {
                paint.background_layers = vec![BackgroundImage::url_with_fit(
                    url,
                    BackgroundImageFit::Contain,
                )];
            }
        }),
    )
    .into_any()
}

fn copy_block(ui: Ui, step: u8) -> AnyView {
    const COPY_MAX_W: f32 = 540.0;
    let (title_key, cue_key) = step_meta(step);
    let title = format!("{}/{ONBOARDING_STEPS} · {}", step + 1, ui.now_t(title_key));

    let mut cue_style = Type::Caption.style();
    {
        let l = Arc::make_mut(&mut cue_style.layout);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.white_space = WhiteSpaceSpec::PreWrap;
    }

    widget(
        Stack::column(0.0)
            .gap_step(gap::step::HAIR)
            .width(LengthSpec::Fill)
            .with_layout(|l| {
                l.pointer_events = Some(PointerEventsSpec::None);
                l.min_width = Some(LengthSpec::Px(0.0));
                l.max_width = Some(LengthSpec::Px(COPY_MAX_W));
            }),
    )
    .key(format!("onboard-step-{step}"))
    .children((
        widget(
            Text::new(title)
                .style(Type::Strong.style())
                .color(SemanticColorRole::Accent),
        ),
        widget(
            Text::new(ui.now_t(cue_key))
                .style(cue_style)
                .color(SemanticColorRole::Muted),
        )
        .key("onboard-step-cue"),
    ))
    .into_any()
}

fn header_row(ui: Ui) -> AnyView {
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| {
                l.pointer_events = Some(PointerEventsSpec::None);
                l.flex_shrink = Some(0.0);
            }),
    )
    .key("onboard-header")
    .children((
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .with_layout(|l| l.pointer_events = Some(PointerEventsSpec::None)),
        )
        .children((
            widget(
                IconGlyph::new(ti::SPARKLES)
                    .size(icon::SM)
                    .role(SemanticColorRole::Accent)
                    .decorative(),
            ),
            widget(
                Text::new(ui.now_t("onboard-welcome"))
                    .style(Type::Caption.style())
                    .color(SemanticColorRole::Muted),
            )
            .visible(move || ui.input.width.get() >= COMPACT_HEADER_BELOW),
            step_indicator(ui),
        )),
        kit::spacer(),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .with_layout(|l| l.pointer_events = Some(PointerEventsSpec::Auto)),
        )
        .children((
            language_picker(ui),
            widget(
                Button::new(ui.now_t("onboard-skip-guide"))
                    .kind(ButtonKind::Ghost)
                    .size(ControlSize::Small),
            )
            .key("onboard-skip-button")
            .on_cx(move |_, _: &Activate, cx| {
                cx.dispatch_program_all(finish_onboarding());
                InputPopupPanel::None.show(cx);
            }),
        )),
    ))
    .into_any()
}

fn step_indicator(ui: Ui) -> AnyView {
    let dots: Vec<AnyView> = (0..ONBOARDING_STEPS)
        .map(|i| {
            widget(
                Stack::row(0.0)
                    .height(LengthSpec::Px(STEP_DOT_SIZE))
                    .radius(RadiusTier::Full)
                    .with_layout(|l| l.pointer_events = Some(PointerEventsSpec::None)),
            )
            .bind(move |s: &mut Stack| {
                let n = ui.onboarding.step.get();
                let role = if i <= n {
                    SemanticColorRole::Accent
                } else {
                    SemanticColorRole::BorderStrong
                };
                let taken = std::mem::replace(s, Stack::row(0.0));
                *s = taken
                    .width(LengthSpec::Px(if i == n {
                        STEP_DOT_ACTIVE_W
                    } else {
                        STEP_DOT_SIZE
                    }))
                    .surface(role);
                s.layout_mut().pointer_events = Some(PointerEventsSpec::None);
            })
            .into_any()
        })
        .collect();
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center)
            .with_layout(|l| l.pointer_events = Some(PointerEventsSpec::None)),
    )
    .key("onboard-step-dots")
    .children(dots)
    .into_any()
}

fn language_picker(ui: Ui) -> AnyView {
    let opts: Vec<SelectOption> = crate::ui::settings::language_options(ui)
        .into_iter()
        .map(|(v, l)| SelectOption::new(v, l))
        .collect();
    let current = ui
        .chrome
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
                    .chrome
                    .settings
                    .with(|x| x.general.locale.clone().unwrap_or_else(|| "system".into()))
                    .into();
                if s.value.as_ref() != Some(&v) {
                    s.value = Some(v);
                }
            })
            .on_cx(|_, e: &SelectChanged, cx| {
                let v = e.value.to_string();
                cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetLocale(
                    (v != "system").then_some(v),
                )));
            }),
        ),
    ))
    .into_any()
}

fn action_row(ui: Ui, step: u8) -> AnyView {
    let back_btn = (step > 0).then(|| {
        widget(
            Button::new(ui.now_t("onboard-back"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("onboard-back-button")
        .on_cx(move |_, _: &Activate, cx| {
            let cur = ui.onboarding.step.get_untracked();
            cx.dispatch_program_all(go_step(cur.saturating_sub(1)));
            InputPopupPanel::None.show(cx);
        })
    });

    let last = step + 1 >= ONBOARDING_STEPS;
    let next_btn = widget(
        Button::new(ui.now_t(if last { "onboard-done" } else { "onboard-next" }))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .key("onboard-next-button")
    .on_cx(move |_, _: &Activate, cx| {
        let cur = ui.onboarding.step.get_untracked();
        if cur + 1 >= ONBOARDING_STEPS {
            cx.dispatch_program_all(finish_onboarding());
            InputPopupPanel::None.show(cx);
        } else {
            cx.dispatch_program_all(go_step(cur + 1));
            InputPopupPanel::None.show(cx);
        }
    });

    widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .with_layout(|l| {
                l.flex_shrink = Some(0.0);
                l.pointer_events = Some(PointerEventsSpec::Auto);
            }),
    )
    .key("onboard-actions")
    .children((back_btn, next_btn))
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::{AccessibilityDumpNode, RuntimeAgentSession};
    use nanatype_settings::Settings;

    fn test_skin() -> Arc<nanatype_skin::PreparedSkin> {
        nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load(nanatype_skin::DEFAULT_SKIN)
            .unwrap()
            .skin
    }

    fn mount(ui: Ui, w: u32, h: u32, dark: bool) -> RuntimeAgentSession {
        ui.input.width.set(w as f32);
        ui.input.height.set(h as f32);
        let id = DocumentId::new(1).unwrap();
        let mut doc = RuntimeDocument::new(id);
        doc.context_mut()
            .set_theme_tokens(crate::ui::kit::theme::compile(dark))
            .unwrap();
        doc.context_mut()
            .mount_view_root(id, move || {
                widget(Stack::fill_column(0.0)).children(inline_stage(ui))
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(doc, w, h).unwrap();
        for _ in 0..3 {
            session.flush().unwrap();
        }
        session
    }

    fn find_by_key<'a>(
        nodes: &'a [AccessibilityDumpNode],
        key: &str,
    ) -> Option<&'a AccessibilityDumpNode> {
        nodes.iter().find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some(key))
        })
    }

    #[test]
    fn arrow_svgs_have_no_text_and_valid_svg_markup() {
        for dark in [false, true] {
            let chrome = Chrome::output(dark);
            for step in 0..ONBOARDING_STEPS {
                let svg = arrow_svg(step, chrome);
                assert!(svg.starts_with("<svg ") && svg.ends_with("</svg>"));
                assert!(!svg.contains("<text"), "resvg loads no fonts (step {step})");
                assert!(svg.contains("<path "));
            }
        }
    }

    #[test]
    fn floating_overlay_has_no_coach_card_and_fits_viewports() {
        for (w, h) in [(480_u32, 560_u32), (360_u32, 380_u32)] {
            for locale in Locale::ALL {
                let mut settings = Settings::default();
                settings.general.onboarding_done = false;
                let ui = Ui::new(Arc::new(settings), test_skin(), locale);
                for step in 0..ONBOARDING_STEPS {
                    ui.onboarding.step.set(step);
                    let session = mount(ui, w, h, step % 2 == 1);
                    let dump = session.accessibility_dump();
                    assert!(
                        find_by_key(&dump, "onboard-coach-card").is_none(),
                        "card-style onboarding must remain removed"
                    );
                    let arrow = find_by_key(&dump, &format!("onboard-arrow-{step}"))
                        .expect("arrow SVG container must exist");
                    assert!(arrow.bounds.width > 0.0 && arrow.bounds.height > 0.0);
                    assert!(find_by_key(&dump, "onboard-step-done-badge").is_none());
                    assert!(find_by_key(&dump, "onboard-fill-sample-btn").is_none());
                    assert!(find_by_key(&dump, "onboard-open-target-btn").is_none());
                    assert!(find_by_key(&dump, "onboard-open-playbook-btn").is_none());
                    let cue =
                        find_by_key(&dump, "onboard-step-cue").expect("guide copy must exist");
                    assert!(cue.label.as_ref().is_some_and(|text| text.contains('\n')));
                    assert!(cue.bounds.x + cue.bounds.width <= w as f32 + 1.0);
                    let actions = find_by_key(&dump, "onboard-actions")
                        .expect("onboarding actions must exist");
                    assert!(
                        actions.bounds.x + actions.bounds.width <= w as f32 + 1.0,
                        "actions overflow right at {w}x{h} step {step} ({locale:?})"
                    );
                    assert!(
                        actions.bounds.y + actions.bounds.height <= h as f32 + 1.0,
                        "actions overflow bottom at {w}x{h} step {step} ({locale:?})"
                    );
                }
            }
        }
    }

    #[test]
    fn overlay_hides_when_popup_or_dialog_opens() {
        let mut settings = Settings::default();
        settings.general.onboarding_done = false;
        let ui = Ui::new(Arc::new(settings), test_skin(), Locale::ZhCn);
        let mut session = mount(ui, 480, 560, false);

        ui.input.popup.set(InputPopupPanel::Appearance);
        for _ in 0..3 {
            session.flush().unwrap();
        }
        assert!(find_by_key(&session.accessibility_dump(), "input-onboarding-hidden").is_some());

        ui.input.popup.set(InputPopupPanel::None);
        for _ in 0..3 {
            session.flush().unwrap();
        }
        let dump = session.accessibility_dump();
        assert!(find_by_key(&dump, "input-onboarding").is_some());
        assert!(find_by_key(&dump, "onboard-fill-sample-btn").is_none());

        ui.input.close_prompt_open.set(true);
        for _ in 0..3 {
            session.flush().unwrap();
        }
        assert!(find_by_key(&session.accessibility_dump(), "input-onboarding-hidden").is_some());
    }
}
