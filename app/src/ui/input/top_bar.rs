//! Floating popup card views (`Windows`, `Appearance`, `Output`) and shared status helpers.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, computed, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Button, FocusWithinChanged, IconButton, IconGlyph, NodeStyle, PopoverAlignment,
    PopoverPlacement, ScrollAxes, ScrollView, Stack, StatusBadge, Switch, Text, TextChanged,
    ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, BackgroundImage, ControlSize, HitTestBehavior, JustifySpec, LengthSpec,
    OverflowSpec, PointerEventsSpec, PositionSpec, RadiusTier, SemanticColorRole, StatusTone,
};
use nanatype_settings::{InputMode, Lock, Settings};

use super::Ui;
use crate::msg::{GlobalAction, Msg, ProfileMsg, WindowMsg};
use crate::ui::kit::{self, FramePaint, Tone, Type, gap, icon, inset};
use crate::ui::settings::{Page, controls};
use crate::ui::{I18N, InputPopupPanel, LinkState};
use crate::windows::WindowKind;

/// Gap between skin thumbnail cards.
const SKIN_GRID_GAP: f32 = gap::CONTROL;
/// Height of the miniature preview well inside each skin thumbnail card.
const SKIN_THUMB_H: f32 = 72.0;
/// Inner padding of each skin thumbnail card.
const SKIN_CARD_PAD: f32 = inset::TIGHT;
/// Width below which top-bar status capsules fold to icons with tooltips.
const COMPACT_TITLEBAR_BELOW: f32 = 450.0;
/// Diameter of compact icon-only controls in the 36px `AppTitleBar`.
const COMPACT_CAPSULE_TARGET: f32 = 26.0;
/// Horizontal padding inside a labeled status capsule.
const CAPSULE_PAD_X: f32 = inset::CHIP_X;
/// Badge dot offset inside compact status capsules.
const BADGE_DOT_OFFSET: f32 = inset::CHIP_Y;
/// Width below which the Appearance skin grid switches from 3 columns to 2.
const SKIN_GRID_NARROW_W: f32 = 480.0;
/// Maximum width of the skin name inside the Appearance status capsule.
pub(super) const SKIN_LABEL_MAX_W: f32 = 68.0;

/// Whether any broadcast overlay (`Display`, `PeerDisplay`, `History`, `Danmaku`) is locked.
pub(super) fn any_overlay_locked(s: &Settings) -> bool {
    s.overlays.any_locked()
}

pub(super) fn active_skin_name(ui: Ui) -> String {
    let id = ui.settings.with(|s| s.skin.id.clone());
    let locale = ui.locale.get();
    ui.skins.with(|rows| {
        rows.iter()
            .find(|r| r.id == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| ui.skin.with(|s| s.display_name(locale.tag())))
    })
}

pub(super) fn output_tone(ui: Ui) -> Tone {
    let display = ui.output_status.with(|s| s.display.clone());
    let obs = ui.links.with(|l| l.obs.clone());
    let states = [&display, &obs];
    if states.iter().any(|s| matches!(s, LinkState::Error(_))) {
        Tone::Danger
    } else if states.iter().any(|s| matches!(s, LinkState::Connected(_))) {
        Tone::Success
    } else if states
        .iter()
        .any(|s| matches!(s, LinkState::Connecting | LinkState::NeedsAuth))
    {
        Tone::Warning
    } else {
        Tone::Off
    }
}

pub(super) fn unlock_badge_button(ui: Ui) -> AnyView {
    let label = ui.now_t("wb-locked-unlock");
    let mut b = IconButton::new(ti::LOCK, label.clone())
        .colors_from_style()
        .size(ControlSize::Small)
        .with_tooltip(label);
    {
        let l = Arc::make_mut(&mut b.style.layout);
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
    b.style.radius = Some(RadiusTier::Full);
    FramePaint::WARNING.apply(&mut b.style);
    widget(b)
        .key("input-status-unlock")
        .visible(move || ui.settings.with(|s| any_overlay_locked(s)))
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(controls::edit(|s| {
                for o in [
                    &mut s.overlays.display,
                    &mut s.overlays.peer_display,
                    &mut s.overlays.history,
                    &mut s.overlays.danmaku,
                ] {
                    o.lock = Lock::Interactive;
                }
            }));
        })
        .into_any()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CapsuleTone {
    Normal,
    Active,
    Highlighted,
    Warning,
}

fn apply_capsule_style(base: &NodeStyle, tone: CapsuleTone, compact: bool) -> NodeStyle {
    let mut st = base.clone();
    {
        let l = Arc::make_mut(&mut st.layout);
        if compact {
            l.width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.min_width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.min_height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.padding_left = Some(LengthSpec::Px(0.0));
            l.padding_right = Some(LengthSpec::Px(0.0));
            l.padding_top = Some(LengthSpec::Px(0.0));
            l.padding_bottom = Some(LengthSpec::Px(0.0));
        } else {
            l.padding_left = Some(LengthSpec::Px(CAPSULE_PAD_X));
            l.padding_right = Some(LengthSpec::Px(CAPSULE_PAD_X));
            l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
            l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
        }
        l.flex_shrink = Some(0.0);
    }
    st.radius = Some(RadiusTier::Full);
    match tone {
        CapsuleTone::Active | CapsuleTone::Highlighted => FramePaint::CHOSEN.apply(&mut st),
        CapsuleTone::Warning => FramePaint::WARNING.apply(&mut st),
        CapsuleTone::Normal if compact => {
            st.background = None;
            st.border = None;
            st.foreground = Some(SemanticColorRole::Muted);
            st.interaction.hovered.background = Some(SemanticColorRole::Hover);
            st.interaction.hovered.foreground = Some(SemanticColorRole::Text);
            st.interaction.hovered.border = None;
        }
        CapsuleTone::Normal => FramePaint::CAPSULE.apply(&mut st),
    }
    if tone == CapsuleTone::Highlighted {
        st = st.ring(SemanticColorRole::Accent, super::onboarding::COACH_RING);
    }
    st
}

pub(super) struct CapsuleContent {
    pub(super) dot: Option<AnyView>,
    pub(super) glyph: nana_ui::runtime::Icon,
    pub(super) text: Option<AnyView>,
}

pub(super) fn status_capsule(
    key: &'static str,
    accessible_label: String,
    compact: bool,
    content: CapsuleContent,
    tone: impl Fn() -> CapsuleTone + Send + Sync + 'static,
    on_press: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let glyph = content.glyph;
    status_capsule_bound(
        key,
        compact,
        content.dot,
        move || glyph,
        move || accessible_label.clone(),
        content.text,
        tone,
        on_press,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn status_capsule_bound(
    key: &'static str,
    compact: bool,
    dot: Option<AnyView>,
    glyph: impl Fn() -> nana_ui::runtime::Icon + Send + Sync + 'static,
    accessible: impl Fn() -> String + Send + Sync + 'static,
    text: Option<AnyView>,
    tone: impl Fn() -> CapsuleTone + Send + Sync + 'static,
    on_press: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    if compact {
        let initial_label = accessible();
        let b = IconButton::new(glyph(), initial_label.clone())
            .colors_from_style()
            .size(ControlSize::Small)
            .with_tooltip(initial_label);
        let base = b.style.clone();
        let btn = widget(b)
            .key(key)
            .bind(move |b: &mut IconButton| {
                let next_glyph = glyph();
                if b.icon != next_glyph {
                    b.icon = next_glyph;
                }
                let next_label: Arc<str> = accessible().into();
                if b.label != next_label {
                    b.label = Arc::clone(&next_label);
                }
                let current_tone = tone();
                let style = apply_capsule_style(&base, current_tone, true);
                if b.style != style {
                    b.style = style;
                }
                let tip = if current_tone == CapsuleTone::Active {
                    None
                } else {
                    Some(nana_ui::runtime::IconButtonTooltip {
                        label: next_label,
                        config: Default::default(),
                    })
                };
                if b.tooltip != tip {
                    b.tooltip = tip;
                }
            })
            .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_press()));
        if let Some(dot) = dot {
            let badge = widget(Stack::row(0.0).with_layout(|l| {
                l.position = PositionSpec::Absolute;
                l.offset_right = Some(LengthSpec::Px(BADGE_DOT_OFFSET));
                l.offset_top = Some(LengthSpec::Px(BADGE_DOT_OFFSET));
                l.pointer_events = Some(PointerEventsSpec::None);
            }))
            .children(dot);
            return widget(Stack::row(0.0).with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.flex_shrink = Some(0.0);
            }))
            .children((btn, badge))
            .into_any();
        }
        return btn.into_any();
    }

    let mut row_items: Vec<AnyView> = Vec::new();
    if let Some(dot) = dot {
        row_items.push(dot);
    }
    let glyph_for_icon = Arc::new(glyph);
    let glyph_read = Arc::clone(&glyph_for_icon);
    row_items.push(
        widget(IconGlyph::new(glyph_for_icon()).size(icon::SM).decorative())
            .bind(move |g: &mut IconGlyph| {
                let next = glyph_read();
                if g.icon != next {
                    g.icon = next;
                }
            })
            .into_any(),
    );
    if let Some(text) = text {
        row_items.push(text);
    }
    let row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center),
    )
    .children(row_items);
    let b = Button::new("")
        .accessible_name(accessible())
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Small);
    let base = b.style.clone();
    widget(b.style(apply_capsule_style(&base, CapsuleTone::Normal, false)))
        .key(key)
        .bind(move |b: &mut Button| {
            let next_label = accessible();
            if b.accessible_name != next_label {
                b.accessible_name = next_label;
            }
            let style = apply_capsule_style(&base, tone(), false);
            if b.style != style {
                b.style = style;
            }
        })
        .children(row)
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_press()))
        .into_any()
}

pub(super) fn toggle_popup_msg(ui: Ui, panel: InputPopupPanel) -> Msg {
    panel.toggled(ui).show_msg(ui)
}

fn popup_status_capsule(
    ui: Ui,
    key: &'static str,
    glyph: nana_ui::runtime::Icon,
    label_key: &'static str,
    panel: InputPopupPanel,
    coach: Option<super::onboarding::CoachTarget>,
    compact: bool,
) -> AnyView {
    let active = computed(move || crate::ui::effective_input_popup(ui) == panel);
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
            } else if coach.is_some_and(|t| super::onboarding::is_target(ui, t)) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, panel),
    );
    super::popup::single_popover(
        ui,
        panel,
        label,
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        capsule,
    )
}

fn appearance_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let active =
        computed(move || crate::ui::effective_input_popup(ui) == InputPopupPanel::Appearance);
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
            } else if super::onboarding::is_target(ui, super::onboarding::CoachTarget::Appearance) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, InputPopupPanel::Appearance),
    );
    let trigger = super::popup::single_popover(
        ui,
        InputPopupPanel::Appearance,
        initial_accessible,
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        capsule,
    );
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .node_ref(ui.onboard_anchor_appearance)
        .children(trigger)
        .into_any()
}

fn output_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let active = computed(move || crate::ui::effective_input_popup(ui) == InputPopupPanel::Output);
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
            } else if super::onboarding::is_target(ui, super::onboarding::CoachTarget::Output) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, InputPopupPanel::Output),
    );
    let trigger = super::popup::single_popover(
        ui,
        InputPopupPanel::Output,
        accessible,
        PopoverPlacement::Bottom,
        PopoverAlignment::End,
        capsule,
    );
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .node_ref(ui.onboard_anchor_output)
        .children(trigger)
        .into_any()
}

fn pin_button(ui: Ui) -> AnyView {
    let label = ui.now_t("windows-on-top");
    let initial = ui
        .settings
        .with_untracked(|s| s.overlays.input.always_on_top);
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
            let on = ui.settings.with(|s| s.overlays.input.always_on_top);
            let next_icon = if on { ti::PINNED } else { ti::PIN };
            if b.icon != next_icon {
                b.icon = next_icon;
            }
            if b.selected != on {
                b.selected = on;
            }
        })
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(controls::edit(|s| {
                s.overlays.input.always_on_top = !s.overlays.input.always_on_top;
            }));
        })
        .into_any()
}

/// Custom 36px IM titlebar for `WindowKind::Input`, hosting danmaku connection
/// status + filter popover on the left and Pin / Live / Appearance / Settings
/// controls + window chrome buttons on the right.
pub(super) fn title_bar(ui: Ui) -> AnyView {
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

fn title_bar_with(ui: Ui, native_controls_override: Option<bool>) -> AnyView {
    let leading_body = dynamic(
        move || ui.locale.get(),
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
                        ui.settings.with(|s| s.general.onboarding_done) && ui.input_chat_open.get()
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
                ui.locale.get(),
                ui.input_width.get() < COMPACT_TITLEBAR_BELOW,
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

/// Shared scrollable card shell for floating popup panels.
pub(super) fn overlay_card_shell(key: &'static str, body: AnyView) -> AnyView {
    overlay_card_shell_with_footer(key, body, None)
}

/// Shared scrollable card shell with an optional pinned bottom action bar.
pub(super) fn overlay_card_shell_with_footer(
    key: &'static str,
    body: AnyView,
    footer: Option<AnyView>,
) -> AnyView {
    let scroll = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.height = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    }))
    .children(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::CONTROL)
                .padding_step(inset::step::CARD, inset::step::PANEL)
                .width(LengthSpec::Fill),
        )
        .children(body),
    );

    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .key(key)
    .children((
        scroll,
        footer.map(|f| {
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .surface(SemanticColorRole::Surface)
                    .with_layout(|l| {
                        l.flex_shrink = Some(0.0);
                    }),
            )
            .children((
                kit::rule(),
                widget(
                    Stack::row(0.0)
                        .padding_step(inset::step::CARD, inset::step::BAR_Y)
                        .width(LengthSpec::Fill),
                )
                .children(f),
            ))
        }),
    ))
    .into_any()
}

fn switch_row(
    label: String,
    key: &'static str,
    checked: impl Fn() -> bool + Send + Sync + 'static,
    on_toggle: impl Fn(bool) -> Msg + Send + Sync + 'static,
) -> AnyView {
    let initial = checked();
    let sw = widget(Switch::new("", initial).accessible_name(label.clone()))
        .key(key)
        .bind(move |s: &mut Switch| s.checked = checked())
        .on_cx(move |_, e: &ToggleChanged, cx| {
            cx.dispatch_program_all(on_toggle(e.checked));
        });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::BAR_Y)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Text::new(label)
                .style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })
                .truncating(),
        ),
        sw,
    ))
    .into_any()
}

/// Merged Live Output & Windows management overlay card (`InputPopupPanel::Output`).
pub(super) fn live_windows_card(ui: Ui) -> AnyView {
    let spout_label = ui.now_t("wb-spout-toggle");
    let spout_switch = widget(
        Switch::new("", ui.settings.with_untracked(|s| s.output.display.enabled))
            .accessible_name(spout_label.clone()),
    )
    .key("input-output-spout-toggle")
    .bind(move |s: &mut Switch| s.checked = ui.settings.with(|c| c.output.display.enabled))
    .on_cx(move |_, e: &ToggleChanged, cx| {
        let checked = e.checked;
        cx.dispatch_program_all(controls::edit(move |s| s.output.display.enabled = checked));
    });

    let spout_title = ui.now_t(if cfg!(target_os = "macos") {
        "output-syphon-live"
    } else {
        "output-spout-live"
    });
    let statuses = widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(
        kit::divided(vec![
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::BAR_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Text::new(spout_title).style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })),
                overlay_status_badge(ui, move || ui.output_status.with(|o| o.display.clone())),
                spout_switch,
            ))
            .into_any(),
            switch_row(
                ui.now_t("window-display"),
                "input-output-display-toggle",
                move || ui.settings.with(|s| s.overlays.display.visible),
                |v| controls::edit(move |s| s.overlays.display.visible = v),
            ),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::CARD, inset::step::BAR_Y)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill),
            )
            .children((
                widget(Text::new(ui.now_t("output-obs-link-short")).style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })),
                overlay_status_badge(ui, move || ui.links.with(|l| l.obs.clone())),
            ))
            .into_any(),
        ]),
    );

    let make_sample_btn = move || {
        widget(
            Button::new(ui.now_t("output-sample"))
                .icon(ti::PLAYER_PLAY)
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .key("input-output-play-sample")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(Msg::PlaySample))
    };

    let obs_steps = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| {
                    (
                        s.output.display.enabled,
                        s.output.display.name.clone(),
                        s.output.display.straight_alpha,
                    )
                }),
            )
        },
        move |(_, (enabled, sender_name, straight_alpha))| {
            if !*enabled {
                let preview_key = if cfg!(target_os = "macos") {
                    "wb-obs-preview-hint-mac"
                } else {
                    "wb-obs-preview-hint"
                };
                let enable_key = if cfg!(target_os = "macos") {
                    "output-obs-enable-mac"
                } else {
                    "output-obs-enable"
                };
                let enable_btn = widget(
                    Button::new(ui.now_t(enable_key))
                        .icon(ti::BROADCAST)
                        .icon_size(icon::SM)
                        .kind(ButtonKind::Primary)
                        .size(ControlSize::Small),
                )
                .key("input-output-enable-spout")
                .on_cx(|_, _: &Activate, cx| {
                    cx.dispatch_program_all(controls::edit(|s| s.output.display.enabled = true));
                });
                return widget(
                    Stack::column(0.0)
                        .gap_step(gap::step::TIGHT)
                        .width(LengthSpec::Fill),
                )
                .children((
                    kit::callout(Tone::Accent, ui.now_t(preview_key)),
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::TIGHT)
                            .wrap(true)
                            .align(AlignSpec::Center),
                    )
                    .children((
                        enable_btn,
                        cfg!(windows).then(|| crate::ui::settings::spout_plugin(ui)),
                        make_sample_btn(),
                    )),
                ))
                .into_any();
            }
            let step1 = ui.tr(
                if cfg!(target_os = "macos") {
                    "wb-obs-step-1-mac"
                } else {
                    "wb-obs-step-1"
                },
                &[("name", sender_name.as_str().into())],
            );
            let step2 = ui.now_t(if *straight_alpha {
                "output-obs-step-alpha-straight"
            } else {
                "output-obs-step-alpha"
            });
            let note = ui.now_t("wb-output-hide-display-note");
            let sender = sender_name.clone();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                kit::callout(Tone::Accent, format!("{step1} · {step2}\n{note}")),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .align(AlignSpec::Center),
                )
                .children((
                    widget(
                        Button::new(ui.tr(
                            "wb-copy-sender",
                            &[("name", sender_name.as_str().into())],
                        ))
                        .icon(ti::COPY)
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                    )
                    .key("input-output-copy-sender")
                    .on_cx(move |_, _: &Activate, cx| {
                        cx.dispatch_program_all(Msg::CopyText(sender.clone()));
                    }),
                    cfg!(windows).then(|| crate::ui::settings::spout_plugin(ui)),
                    make_sample_btn(),
                )),
            ))
            .into_any()
        },
    );

    let obs_btn = widget(
        Button::new(ui.now_t("wb-open-output-settings"))
            .icon(ti::EXTERNAL_LINK)
            .icon_size(icon::SM)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-output-open-settings")
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(ui, cx);
        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
            page: Page::StreamExtend,
            subtab: 0,
            advanced: false,
        }));
    });

    let window_rows = kit::divided(vec![
        switch_row(
            ui.now_t("window-history"),
            "input-win-toggle-history",
            move || ui.settings.with(|s| s.overlays.history.visible),
            |v| controls::edit(move |s| s.overlays.history.visible = v),
        ),
        switch_row(
            ui.now_t("window-danmaku"),
            "input-win-toggle-danmaku",
            move || {
                ui.settings
                    .with(|s| s.history.chat.separate && s.overlays.danmaku.visible)
            },
            |v| {
                controls::edit(move |s| {
                    s.history.chat.separate = v;
                    s.overlays.danmaku.visible = v;
                })
            },
        ),
        switch_row(
            ui.now_t("window-script"),
            "input-win-toggle-script",
            move || ui.script_window_open.get(),
            |_| Msg::Window(WindowMsg::Toggle(WindowKind::Script)),
        ),
    ]);

    let windows_card =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(window_rows);

    let lock_btn = widget(
        Button::new(ui.now_t("wb-lock-all"))
            .kind(ButtonKind::Subtle)
            .size(ControlSize::Small),
    )
    .key("input-win-lock-toggle")
    .bind(move |b: &mut Button| {
        let locked = ui.settings.with(|s| any_overlay_locked(s));
        let label = I18N.t_in(
            ui.locale.get(),
            if locked {
                "wb-unlock-all"
            } else {
                "wb-lock-all"
            },
        );
        if b.label != label {
            b.label = label;
        }
        b.icon = Some(if locked { ti::LOCK_OPEN } else { ti::LOCK });
    })
    .on_cx(move |_, _: &Activate, cx| {
        let any_locked = ui.settings.with_untracked(|s| any_overlay_locked(s));
        cx.dispatch_program_all(controls::edit(move |s| {
            let target = if any_locked {
                Lock::Interactive
            } else {
                Lock::Locked
            };
            for o in [
                &mut s.overlays.display,
                &mut s.overlays.peer_display,
                &mut s.overlays.history,
                &mut s.overlays.danmaku,
            ] {
                o.lock = target;
            }
        }));
    });

    let reset_btn = widget(
        Button::new(ui.now_t("wb-reset-positions"))
            .icon(ti::REFRESH)
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small),
    )
    .key("input-win-reset-positions")
    .on_cx(|_, _: &Activate, cx| {
        for kind in [
            WindowKind::Display,
            WindowKind::History,
            WindowKind::Danmaku,
            WindowKind::Script,
        ] {
            cx.dispatch_program_all(Msg::Window(WindowMsg::Reset(kind)));
        }
    });

    let footer_actions = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((lock_btn, reset_btn, kit::spacer(), obs_btn));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((
            Type::Overline.view(ui.now_t("wb-output-section")),
            statuses,
            obs_steps,
        )),
        kit::rule(),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((
            Type::Overline.view(ui.now_t("wb-windows-section")),
            windows_card,
        )),
    ))
    .into_any();

    overlay_card_shell_with_footer(
        "input-overlay-output",
        body,
        Some(footer_actions.into_any()),
    )
}

fn choice_card_style(active: bool) -> NodeStyle {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
        l.padding_top = Some(LengthSpec::Px(inset::TIGHT));
        l.padding_bottom = Some(LengthSpec::Px(inset::TIGHT));
    }
    st.radius = Some(RadiusTier::Md);
    FramePaint::chosen_or(active, FramePaint::CARD).apply(&mut st);
    st
}

fn mode_card_style(active: bool) -> NodeStyle {
    let mut st = choice_card_style(active);
    let l = Arc::make_mut(&mut st.layout);
    l.width = Some(LengthSpec::Fill);
    l.padding_left = Some(LengthSpec::Px(inset::PANEL));
    l.padding_right = Some(LengthSpec::Px(inset::PANEL));
    l.padding_top = Some(LengthSpec::Px(inset::BAR_Y));
    l.padding_bottom = Some(LengthSpec::Px(inset::BAR_Y));
    st
}

fn skin_thumb_card_style(active: bool) -> NodeStyle {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Fill);
        l.padding_left = Some(LengthSpec::Px(SKIN_CARD_PAD));
        l.padding_right = Some(LengthSpec::Px(SKIN_CARD_PAD));
        l.padding_top = Some(LengthSpec::Px(SKIN_CARD_PAD));
        l.padding_bottom = Some(LengthSpec::Px(SKIN_CARD_PAD));
    }
    st.radius = Some(RadiusTier::Md);
    FramePaint::chosen_or(active, FramePaint::CARD).apply(&mut st);
    if active {
        st = st.ring(SemanticColorRole::Accent, kit::HAIRLINE);
    }
    st
}

/// Overlay card ②: Profile switching and Quick Skin switching.
pub(super) fn appearance_card(ui: Ui) -> AnyView {
    let skins_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.skins.with(|rows| Arc::as_ptr(rows) as usize),
                ui.chrome_dark.get(),
                super::popup::popover_width(InputPopupPanel::Appearance, ui.input_width.get())
                    < SKIN_GRID_NARROW_W,
            )
        },
        move |(_, _, dark, narrow)| {
            let rows = ui.skins.get_untracked();
            let cols = if *narrow { 2.0 } else { 3.0 };
            let col_pct = 100.0 / cols;
            let col_offset = -(SKIN_GRID_GAP * (cols - 1.0) / cols) - kit::HAIRLINE;
            let cards: Vec<AnyView> = rows
                .iter()
                .map(|row| {
                    let id = row.id.clone();
                    let id_for_check = id.clone();
                    let id_for_style = id.clone();
                    let initial_active = ui.settings.with_untracked(|s| s.skin.id == id);
                    let backdrop = BackgroundImage::url(kit::checker_url(*dark));
                    let well = widget(
                        Stack::row(0.0)
                            .width(LengthSpec::Fill)
                            .height(LengthSpec::Px(SKIN_THUMB_H))
                            .align(AlignSpec::Center)
                            .justify(JustifySpec::Center)
                            .radius(RadiusTier::Sm)
                            .with_layout(move |l| {
                                l.position = PositionSpec::Relative;
                                l.overflow_x = OverflowSpec::Hidden;
                                l.overflow_y = OverflowSpec::Hidden;
                                l.paint.background_layers = vec![backdrop];
                            }),
                    )
                    .children(crate::ui::settings::skin_grid::miniature(
                        &crate::ui::settings::skin_grid::thumb(row),
                    ));

                    let label_row = widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::HAIR)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill)
                            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                    )
                    .children((
                        widget(
                            Text::new(row.name.clone())
                                .decorative()
                                .style(Type::Small.one_line()),
                        ),
                        widget(
                            IconGlyph::new(ti::CHECK)
                                .size(icon::SM)
                                .role(SemanticColorRole::AccentOnSoft)
                                .decorative(),
                        )
                        .visible(move || ui.settings.with(|s| s.skin.id == id_for_check)),
                    ));

                    let body = widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::TIGHT)
                            .width(LengthSpec::Fill)
                            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
                    )
                    .children((well, label_row));

                    let b = Button::new("")
                        .accessible_name(row.name.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(skin_thumb_card_style(initial_active));

                    let broken = row.error.is_some();
                    let card_btn = widget(b)
                        .key(format!("input-skin-choice-{}", row.id))
                        .bind(move |b: &mut Button| {
                            b.disabled = broken;
                            let active = ui.settings.with(|s| s.skin.id == id_for_style);
                            let next = skin_thumb_card_style(active);
                            if b.style != next {
                                b.style = next;
                            }
                        })
                        .children(body)
                        .on_cx(move |_, _: &Activate, cx| {
                            if broken {
                                return;
                            }
                            let id = id.clone();
                            cx.dispatch_program_all(controls::edit(move |s| s.skin.id = id));
                        });

                    widget(Stack::column(0.0).with_layout(move |l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.width = Some(crate::ui::surface::calc(col_pct, col_offset));
                    }))
                    .children(card_btn)
                    .into_any()
                })
                .collect();
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(cards)
            .into_any()
        },
    );

    let profiles_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.backup.with(|b| b.profiles.clone()),
                ui.settings.with(|s| s.general.profile.clone()),
            )
        },
        move |(_, profiles, active)| {
            if profiles.is_empty() {
                return widget(
                    Text::new(ui.now_t("wb-no-profiles"))
                        .style(Type::Caption.style())
                        .color(SemanticColorRole::Muted),
                )
                .into_any();
            }
            let buttons: Vec<AnyView> = profiles
                .iter()
                .map(|(id, name)| {
                    let id = id.clone();
                    let is_active = active.as_deref() == Some(id.as_str());
                    let b = Button::new("")
                        .accessible_name(name.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(choice_card_style(is_active));
                    widget(b)
                        .key(format!("input-profile-choice-{id}"))
                        .children(
                            widget(
                                Stack::row(0.0)
                                    .gap_step(gap::step::TIGHT)
                                    .align(AlignSpec::Center),
                            )
                            .children((
                                widget(
                                    Text::new(name.clone())
                                        .decorative()
                                        .style({
                                            let mut st = Type::Small.style();
                                            Arc::make_mut(&mut st.layout).min_width =
                                                Some(LengthSpec::Px(0.0));
                                            st
                                        })
                                        .truncating(),
                                ),
                                is_active.then(|| {
                                    widget(
                                        IconGlyph::new(ti::CHECK)
                                            .size(icon::SM)
                                            .role(SemanticColorRole::AccentOnSoft)
                                            .decorative(),
                                    )
                                }),
                            )),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Profile(ProfileMsg::Switch(id.clone())));
                        })
                        .into_any()
                })
                .collect();
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .wrap(true)
                    .width(LengthSpec::Fill),
            )
            .children(buttons)
            .into_any()
        },
    );

    let skins_header = Type::Overline.view(ui.now_t("settings-skins"));
    let profiles_header = Type::Overline.view(ui.now_t("general-profiles"));

    let footer = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .wrap(true)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        kit::spacer(),
        widget(
            Button::new(ui.now_t("wb-open-profiles-settings"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-appearance-open-profiles")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::RolesProfiles,
                subtab: 0,
                advanced: false,
            }));
        }),
        widget(
            Button::new(ui.now_t("wb-open-skins-settings"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-appearance-open-skins")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::LookPlayback,
                subtab: 0,
                advanced: false,
            }));
        }),
    ))
    .into_any();

    let single_line_row =
        widget(kit::card_frame(RadiusTier::Lg).width(LengthSpec::Fill)).children(switch_row(
            ui.now_t("skins-single-line"),
            "input-single-line-toggle",
            move || ui.settings.with(|s| s.skin.single_line),
            |v| controls::edit(move |s| s.skin.single_line = v),
        ));

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::GROUP)
            .width(LengthSpec::Fill),
    )
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((profiles_header, profiles_list)),
        kit::rule(),
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::TIGHT)
                .width(LengthSpec::Fill),
        )
        .children((skins_header, single_line_row, skins_list)),
    ))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-appearance", body, Some(footer))
}

/// Overlay card ③: Active speaker name editing and multi-character switching.
pub(super) fn character_card(ui: Ui) -> AnyView {
    let speaker_focused = signal(false);
    let initial_speaker = ui
        .settings
        .with_untracked(|s| s.general.active_character().name);
    let speaker_row = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        Type::Overline.view(ui.now_t("onboard-speaker")),
        widget(
            kit::text_input(initial_speaker)
                .label(ui.now_t("onboard-speaker"))
                .placeholder(ui.now_t("general-speaker-hint"))
                .size(ControlSize::Small),
        )
        .key("input-character-speaker")
        .on(move |e: &FocusWithinChanged| {
            speaker_focused.set_if_changed(e.focused);
        })
        .bind(move |t: &mut nana_ui::runtime::TextInput| {
            if !speaker_focused.get() {
                let next = ui.settings.with(|s| s.general.active_character().name);
                if t.state.value.as_ref() != next.as_str() {
                    t.state.replace_value(next);
                }
            }
        })
        .on_cx(|_, e: &TextChanged, cx| {
            let v = e.value.to_string();
            cx.dispatch_program_all(controls::edit(move |s| {
                let i = s.general.character;
                if let Some(c) = s.general.characters.get_mut(i) {
                    c.name = v;
                }
            }));
        }),
    ));

    let characters_list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| {
                    let names: Vec<String> = s
                        .general
                        .characters
                        .iter()
                        .enumerate()
                        .map(|(i, c)| crate::ui::character_name(ui, i, c))
                        .collect();
                    (names, s.general.character)
                }),
            )
        },
        move |(_, (names, _active))| {
            let active = ui.settings.with(|s| s.general.character);
            let buttons: Vec<AnyView> = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let is_active = i == active;
                    let b = Button::new("")
                        .accessible_name(name.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(choice_card_style(is_active));
                    widget(b)
                        .key(format!("input-character-choice-{i}"))
                        .children(
                            widget(
                                Stack::row(0.0)
                                    .gap_step(gap::step::TIGHT)
                                    .align(AlignSpec::Center),
                            )
                            .children((
                                widget(
                                    Text::new(name.clone())
                                        .decorative()
                                        .style({
                                            let mut st = Type::Small.style();
                                            Arc::make_mut(&mut st.layout).min_width =
                                                Some(LengthSpec::Px(0.0));
                                            st
                                        })
                                        .truncating(),
                                ),
                                is_active.then(|| {
                                    widget(
                                        IconGlyph::new(ti::CHECK)
                                            .size(icon::SM)
                                            .role(SemanticColorRole::AccentOnSoft)
                                            .decorative(),
                                    )
                                }),
                            )),
                        )
                        .on_cx(move |_, _: &Activate, cx| {
                            cx.dispatch_program_all(Msg::Hotkey(GlobalAction::Character(i)));
                        })
                        .into_any()
                })
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children((
                kit::rule(),
                Type::Overline.view(ui.now_t("settings-roles-profiles")),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .wrap(true)
                        .width(LengthSpec::Fill),
                )
                .children(buttons),
            ))
            .into_any()
        },
    )
    .visible(move || ui.settings.with(|s| s.general.characters.len() >= 2));

    let footer = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center),
    )
    .children((
        widget(Stack::spacer()),
        widget(
            Button::new(ui.now_t("wb-open-characters-settings"))
                .icon(ti::EXTERNAL_LINK)
                .icon_size(icon::SM)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-character-open-settings")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: Page::RolesProfiles,
                subtab: 0,
                advanced: false,
            }));
        }),
    ))
    .into_any();

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::CONTROL)
            .width(LengthSpec::Fill),
    )
    .children((speaker_row, characters_list))
    .into_any();

    overlay_card_shell_with_footer("input-overlay-character", body, Some(footer))
}

/// Overlay card ④: Input Mode switcher (Compose / Mirror / Script) with descriptions.
pub(super) fn mode_card(ui: Ui) -> AnyView {
    let body = dynamic(
        move || (ui.locale.get(), ui.settings.with(|s| s.general.input_mode)),
        move |(_, current)| {
            let cards: Vec<AnyView> = [
                (
                    InputMode::Compose,
                    "input-mode-choice-compose",
                    ti::KEYBOARD,
                    "mode-compose",
                    "mode-compose-hint",
                ),
                (
                    InputMode::Mirror,
                    "input-mode-choice-mirror",
                    ti::BOLT,
                    "mode-mirror",
                    "mode-mirror-hint",
                ),
                (
                    InputMode::Script,
                    "input-mode-choice-script",
                    ti::FILE_TEXT,
                    "mode-script",
                    "mode-script-hint",
                ),
            ]
            .into_iter()
            .map(|(mode, key_id, glyph, title_key, hint_key)| {
                let active = *current == mode;
                let mut st = mode_card_style(active);
                if active && mode == InputMode::Mirror {
                    st.border = Some(SemanticColorRole::Warning);
                    st.interaction.hovered.border = Some(SemanticColorRole::Warning);
                }
                let title = ui.now_t(title_key);
                let hint = ui.now_t(hint_key);
                widget(
                    Button::new("")
                        .accessible_name(title.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(st),
                )
                .key(key_id)
                .children(
                    widget(
                        Stack::row(0.0)
                            .gap_step(gap::step::CONTROL)
                            .align(AlignSpec::Center)
                            .width(LengthSpec::Fill),
                    )
                    .children((
                        widget(IconGlyph::new(glyph).size(icon::MD).decorative()),
                        widget(
                            Stack::column(0.0)
                                .gap_step(gap::step::HAIR)
                                .with_layout(|l| {
                                    l.flex_grow = Some(1.0);
                                    l.flex_shrink = Some(1.0);
                                    l.min_width = Some(LengthSpec::Px(0.0));
                                }),
                        )
                        .children((
                            widget(Text::new(title).decorative().style(Type::Strong.style())),
                            widget(
                                Text::new(hint)
                                    .decorative()
                                    .style(Type::Caption.style())
                                    .color(SemanticColorRole::Muted),
                            ),
                        )),
                        active.then(|| {
                            widget(
                                IconGlyph::new(ti::CHECK)
                                    .size(icon::SM)
                                    .role(SemanticColorRole::AccentOnSoft)
                                    .decorative(),
                            )
                        }),
                    )),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    InputPopupPanel::None.show(ui, cx);
                    cx.dispatch_program_all(controls::edit(move |s| s.general.input_mode = mode));
                    if mode == InputMode::Script {
                        cx.dispatch_program_all(Msg::Window(WindowMsg::Show(WindowKind::Script)));
                    }
                })
                .into_any()
            })
            .collect();

            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(cards)
            .into_any()
        },
    )
    .into_any();

    overlay_card_shell("input-overlay-mode", body)
}

fn overlay_status_badge(
    ui: Ui,
    read: impl Fn() -> LinkState + Send + Sync + Copy + 'static,
) -> AnyView {
    let describe = move || {
        let locale = ui.locale.get();
        match read() {
            LinkState::Off => (I18N.t_in(locale, "int-status-off"), StatusTone::Neutral),
            LinkState::Connecting => (
                I18N.t_in(locale, "int-status-connecting"),
                StatusTone::Warning,
            ),
            LinkState::Connected(text) => (text, StatusTone::Success),
            LinkState::NeedsAuth => (
                I18N.t_in(locale, "int-status-needs-token"),
                StatusTone::Warning,
            ),
            LinkState::Error(text) => (text, StatusTone::Danger),
        }
    };
    let (label, tone) = describe();
    widget(StatusBadge::new(label, tone).compact(true))
        .bind(move |b: &mut StatusBadge| {
            let (label, tone) = describe();
            let next: Arc<str> = label.into();
            if b.label != next {
                b.label = next;
            }
            b.tone = tone;
        })
        .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_i18n::Locale;

    #[test]
    fn title_bar_fits_at_360px_for_both_windows_and_macos_chrome() {
        let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        let mut settings = Settings::default();
        settings.general.onboarding_done = true;
        for native_controls in [false, true] {
            let ui = Ui::new(Arc::new(settings.clone()), skin.clone(), Locale::ZhCn);
            ui.input_width.set(360.0);
            let id = DocumentId::new(1).unwrap();
            let mut document = RuntimeDocument::new(id);
            document
                .context_mut()
                .set_theme_tokens(crate::ui::kit::theme::compile(false))
                .unwrap();
            document
                .context_mut()
                .mount_view_root(id, move || title_bar_with(ui, Some(native_controls)))
                .unwrap();
            let mut session = RuntimeAgentSession::new(document, 360, 36).unwrap();
            session.flush().unwrap();
            let nodes = session.accessibility_dump();
            let find = |key: &str| {
                &nodes
                    .iter()
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.rsplit('/').next() == Some(key))
                    })
                    .unwrap_or_else(|| panic!("missing {key} (native_controls={native_controls})"))
                    .bounds
            };
            let chat_toggle = find("input-chat-toggle");
            let filter = find("input-chat-filter");
            let pin = find("input-titlebar-pin");
            let output = find("input-status-output");
            let appearance = find("input-status-appearance");
            let settings_btn = find("input-status-settings");
            for (name, b) in [
                ("chat_toggle", chat_toggle),
                ("filter", filter),
                ("pin", pin),
                ("output", output),
                ("appearance", appearance),
                ("settings", settings_btn),
            ] {
                assert!(
                    b.width > 0.0 && b.height > 0.0 && b.x >= 0.0 && b.x + b.width <= 360.5,
                    "{name} clipped (native_controls={native_controls}): {b:?}"
                );
            }
            assert!(
                output.x > filter.x + filter.width + 4.0,
                "insufficient drag gap (native_controls={native_controls}): filter={filter:?}, output={output:?}"
            );
            assert!(
                pin.x > settings_btn.x + settings_btn.width,
                "pin should sit at trailing edge after settings (native_controls={native_controls}): settings={settings_btn:?}, pin={pin:?}"
            );
            if !native_controls {
                assert!(
                    (chat_toggle.x - inset::BAR_X).abs() <= 1.0,
                    "expected chat toggle left inset {}, got {}",
                    inset::BAR_X,
                    chat_toggle.x
                );
                let status = find("input-chat-status");
                assert!(
                    status.x >= chat_toggle.x + chat_toggle.width,
                    "expected danmaku status strip to follow chat toggle: toggle={chat_toggle:?}, status={status:?}"
                );
            }
        }
    }
}
