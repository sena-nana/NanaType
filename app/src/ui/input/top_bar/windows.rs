use super::*;
use crate::ui::input::{onboarding, popup};

const COMPACT_TITLEBAR_BELOW: f32 = 450.0;

fn popup_status_capsule(
    ui: Ui,
    key: &'static str,
    glyph: nana_ui::runtime::Icon,
    label_key: &'static str,
    panel: InputPopupPanel,
    coach: Option<onboarding::CoachTarget>,
    compact: bool,
) -> AnyView {
    let active = computed(move || popup::is_panel_active(ui, panel));
    let label = ui.now_t(label_key);
    let text = Some(
        widget(
            Text::new(label.clone())
                .decorative()
                .style(Type::Micro.style()),
        )
        .into_any(),
    );
    let capsule = status_capsule(
        key,
        label.clone(),
        compact,
        CapsuleContent {
            dot: None,
            glyph,
            text,
        },
        move || {
            if active.get() {
                CapsuleTone::Active
            } else if coach.is_some_and(|t| onboarding::is_target(ui, t)) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, panel),
    );
    popup::single_popover(
        ui,
        panel,
        label,
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        capsule,
    )
}

fn appearance_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let active = computed(move || popup::is_panel_active(ui, InputPopupPanel::Appearance));
    let initial_skin = active_skin_name(ui);
    let initial_accessible = format!("{} · {initial_skin}", ui.now_t("wb-appearance"));
    let mut label_style = Type::Micro.style();
    Arc::make_mut(&mut label_style.layout).max_width = Some(LengthSpec::Px(SKIN_LABEL_MAX_W));
    let text = Some(
        widget(
            Text::new(initial_skin)
                .decorative()
                .style(label_style)
                .truncating(),
        )
        .bind(move |t: &mut Text| {
            let next = active_skin_name(ui);
            if t.value != next {
                t.value = next;
            }
        })
        .into_any(),
    );
    let capsule = status_capsule_bound(
        "input-status-appearance",
        compact,
        None,
        || ti::PALETTE,
        move || format!("{} · {}", ui.now_t("wb-appearance"), active_skin_name(ui)),
        text,
        move || {
            if active.get() {
                CapsuleTone::Active
            } else if onboarding::is_target(ui, onboarding::CoachTarget::Appearance) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, InputPopupPanel::Appearance),
    );
    let trigger = popup::single_popover(
        ui,
        InputPopupPanel::Appearance,
        initial_accessible,
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        capsule,
    );
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .node_ref(ui.onboarding.anchor_appearance)
        .children(trigger)
        .into_any()
}

fn output_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let active = computed(move || popup::is_panel_active(ui, InputPopupPanel::Output));
    let dot = widget(kit::dot_frame())
        .bind(move |s: &mut Stack| {
            *s = kit::dot_frame().surface(output_tone(ui).role());
        })
        .into_any();
    let short_label = ui.now_t("wb-live");
    let accessible = ui.now_t("wb-live-tooltip");
    let text = Some(
        widget(
            Text::new(short_label)
                .decorative()
                .style(Type::Micro.style()),
        )
        .into_any(),
    );
    let capsule = status_capsule(
        "input-status-output",
        accessible.clone(),
        compact,
        CapsuleContent {
            dot: Some(dot),
            glyph: ti::BROADCAST,
            text,
        },
        move || {
            if active.get() {
                CapsuleTone::Active
            } else if onboarding::is_target(ui, onboarding::CoachTarget::Output) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, InputPopupPanel::Output),
    );
    let trigger = popup::single_popover(
        ui,
        InputPopupPanel::Output,
        accessible,
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        capsule,
    );
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .node_ref(ui.onboarding.anchor_output)
        .children(trigger)
        .into_any()
}

fn pin_button(ui: Ui) -> AnyView {
    let label = ui.now_t("windows-on-top");
    let initial = ui.chrome.settings.with_untracked(|s| s.input.always_on_top);
    let mut btn = IconButton::new(if initial { ti::PINNED } else { ti::PIN }, label.clone())
        .size(ControlSize::Small)
        .with_tooltip(label);
    {
        let l = Arc::make_mut(&mut btn.style.layout);
        l.width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.min_width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.min_height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.padding_left = Some(LengthSpec::Px(0.0));
        l.padding_right = Some(LengthSpec::Px(0.0));
        l.padding_top = Some(LengthSpec::Px(0.0));
        l.padding_bottom = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
    }
    btn.style.radius = Some(RadiusTier::Full);
    widget(btn)
        .key("input-titlebar-pin")
        .bind(move |b: &mut IconButton| {
            let on = ui.chrome.settings.with(|s| s.input.always_on_top);
            let next_icon = if on { ti::PINNED } else { ti::PIN };
            if b.icon != next_icon {
                b.icon = next_icon;
            }
            if b.selected != on {
                b.selected = on;
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            let next = !ui.chrome.settings.with_untracked(|s| s.input.always_on_top);
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetInputAlwaysOnTop(next)));
        })
        .into_any()
}

/// Custom 36px IM titlebar for `AppWindow::Input`, hosting danmaku connection
/// status + filter popover on the left and Pin / Live / Appearance / Settings
/// controls + window chrome buttons on the right.
pub(in crate::ui::input) fn title_bar(ui: Ui) -> AnyView {
    title_bar_with(ui, None)
}

fn titlebar_vrule() -> AnyView {
    const TITLEBAR_DIVIDER_H: f32 = 14.0;
    const TITLEBAR_DIVIDER_MARGIN: f32 = 2.0;
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(kit::HAIRLINE))
            .height(LengthSpec::Px(TITLEBAR_DIVIDER_H))
            .surface(SemanticColorRole::BorderStrong)
            .with_layout(|l| {
                l.margin_left = Some(LengthSpec::Px(TITLEBAR_DIVIDER_MARGIN));
                l.margin_right = Some(LengthSpec::Px(TITLEBAR_DIVIDER_MARGIN));
                l.flex_shrink = Some(0.0);
            }),
    )
    .into_any()
}

pub(super) fn title_bar_with(ui: Ui, native_controls_override: Option<bool>) -> AnyView {
    let leading_body = dynamic(
        move || ui.chrome.locale.get(),
        move |_| {
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::HAIR)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.overflow_x = OverflowSpec::Hidden;
                        l.hit_test = Some(HitTestBehavior::Drag);
                    }),
            )
            .children((
                crate::ui::danmaku::chat_collapse_button(ui),
                crate::ui::danmaku::chat_status_strip(ui),
                widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
                    .visible(move || {
                        ui.chrome.settings.with(|s| s.general.onboarding_done)
                            && ui.input.chat_open.get()
                    })
                    .children(crate::ui::danmaku::chat_filter_button(ui)),
            ))
            .into_any()
        },
    );
    // Keep a persistent outer container as the AppTitleBar slot node across
    // reactive rebuilds of `dynamic(...)`.
    let leading = widget(Stack::row(0.0).align(AlignSpec::Center).with_layout(|l| {
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
        l.overflow_x = OverflowSpec::Hidden;
        l.hit_test = Some(HitTestBehavior::Drag);
    }))
    .children(leading_body);

    let trailing_body = dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.input.width.get() < COMPACT_TITLEBAR_BELOW,
            )
        },
        move |(_, compact)| {
            let compact = *compact;
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::HAIR)
                    .align(AlignSpec::Center)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((
                output_status_capsule(ui, compact),
                lyrics_status_capsule(ui, compact),
                unlock_badge_button(ui),
                appearance_status_capsule(ui, compact),
                popup_status_capsule(
                    ui,
                    "input-status-settings",
                    ti::ADJUSTMENTS,
                    "wb-settings",
                    InputPopupPanel::QuickSettings,
                    None,
                    compact,
                ),
                titlebar_vrule(),
                pin_button(ui),
            ))
            .into_any()
        },
    );
    let trailing = widget(
        Stack::row(0.0)
            .align(AlignSpec::Center)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children(trailing_body);

    let mut bar = nana_ui::runtime::AppTitleBar::new("")
        .edge_inset(inset::step::BAR_X)
        .drag_enabled(true)
        .show_window_controls(true);
    if let Some(native) = native_controls_override {
        bar = bar.native_controls(native);
    }
    widget(bar)
        .key("input-title-bar")
        .leading(leading)
        .trailing(trailing)
        .into_any()
}
