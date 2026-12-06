//! In-window anchored [`Popover`] hosts for the Input Workbench panels.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, computed, dynamic, on_mount, widget};
use nana_ui::runtime::{
    Activate, Button, IconButton, MutationQueue, Popover, PopoverAlignment, PopoverClosed,
    PopoverPlacement, PopoverToggled, Stack, Text,
};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, OverflowSpec, SemanticColorRole};

use super::Ui;
use crate::msg::{Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, Type, gap, inset};

/// Minimum horizontal margin from the Input viewport edges for anchored popovers.
const POPOVER_VIEWPORT_INSET: f32 = 8.0;
/// Gap between a trigger control and its anchored popover surface.
const POPOVER_GAP: f32 = 6.0;
/// Hairline inset matching `MenuSurfaceVisual`'s 1px border so inner content stays inside the border annulus.
const POPOVER_BORDER_INSET: f32 = kit::HAIRLINE;
/// Concentric corner radius for the clipped inner stack (`RADIUS_MD - POPOVER_BORDER_INSET`).
const POPOVER_INNER_RADIUS: f32 = kit::theme::RADIUS_MD - POPOVER_BORDER_INSET;
/// Minimum clamped popover width/height inside small Input windows.
const POPOVER_MIN_WIDTH: f32 = 160.0;
const POPOVER_MIN_HEIGHT: f32 = 180.0;
/// Vertical room reserved above/below anchored popovers for title bar, footer, or toolbar.
const POPOVER_TOP_CLEARANCE: f32 = 50.0;
const POPOVER_FOOTER_CLEARANCE: f32 = 60.0;
const POPOVER_TOOLBAR_CLEARANCE: f32 = 150.0;

/// Effective popover width clamped within the Input window's width.
pub(super) fn popover_width(panel: InputPopupPanel, input_w: f32) -> f32 {
    let max_w = (input_w - 2.0 * POPOVER_VIEWPORT_INSET).max(POPOVER_MIN_WIDTH);
    panel.size().0.min(max_w)
}

/// Effective popover height clamped within the Input window's available vertical room.
pub(super) fn popover_height(
    panel: InputPopupPanel,
    input_h: f32,
    placement: PopoverPlacement,
) -> f32 {
    let reserved = match placement {
        PopoverPlacement::Bottom => POPOVER_TOP_CLEARANCE,
        PopoverPlacement::Top
            if matches!(panel, InputPopupPanel::Mode | InputPopupPanel::Character) =>
        {
            POPOVER_FOOTER_CLEARANCE
        }
        _ => POPOVER_TOOLBAR_CLEARANCE,
    };
    let max_h = (input_h - reserved).max(POPOVER_MIN_HEIGHT);
    panel.size().1.min(max_h)
}

fn authoring_popup_shell(
    ui: Ui,
    key: &'static str,
    title_key: &'static str,
    body: AnyView,
) -> AnyView {
    let header = widget(
        Stack::bar(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::BAR_Y)
            .surface(SemanticColorRole::Surface)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.flex_shrink = Some(0.0)),
    )
    .children((
        widget(
            Text::new(ui.now_t(title_key))
                .style({
                    let mut st = Type::Title.style();
                    std::sync::Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                    st
                })
                .truncating(),
        ),
        widget(Stack::spacer()),
        widget(
            IconButton::new(ti::X, ui.now_t("playbook-close"))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("playbook-close")),
        )
        .key("input-popup-close")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
        }),
    ));

    let body_wrap = widget(
        Stack::fill_column(0.0)
            .padding_step(inset::step::CARD, inset::step::BAR_Y)
            .with_layout(|l| {
                l.height = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
            }),
    )
    .children(body);

    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .key(key)
    .children((header, kit::rule(), body_wrap))
    .into_any()
}

/// Content view for an anchored [`InputPopupPanel`].
pub(super) fn panel_content(ui: Ui, panel: InputPopupPanel) -> AnyView {
    match panel {
        InputPopupPanel::None | InputPopupPanel::Playbook => widget(Stack::row(0.0)).into_any(),
        InputPopupPanel::Stickers => authoring_popup_shell(
            ui,
            "input-popup-stickers",
            "dock-stickers",
            super::stickers::panel(ui),
        ),
        InputPopupPanel::Phrases => authoring_popup_shell(
            ui,
            "input-popup-phrases",
            "tb-phrases",
            super::workspace::phrases(ui),
        ),
        InputPopupPanel::Effects => authoring_popup_shell(
            ui,
            "input-popup-effects",
            "wb-drawer-effects",
            super::controls::panel(ui),
        ),
        InputPopupPanel::VoiceOptions => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-voice-options",
            ui.now_t("wb-voice-options-title"),
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((
                crate::ui::speech::mode(ui),
                crate::ui::speech::resume_only_action(ui),
                widget(
                    Button::new(ui.now_t("speech-settings"))
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                )
                .on_cx(move |_, _: &Activate, cx| {
                    InputPopupPanel::None.show(ui, cx);
                    cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                        page: crate::ui::settings::Page::AssetsVoice,
                        subtab: 1,
                        advanced: false,
                    }));
                }),
            ))
            .into_any(),
        ),
        InputPopupPanel::Color => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-color",
            ui.now_t("tb-color"),
            super::panels::color_panel(ui),
        ),
        InputPopupPanel::Size => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-size",
            ui.now_t("tb-size"),
            super::panels::size_panel(ui),
        ),
        InputPopupPanel::Font => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-font",
            ui.now_t("tb-font"),
            super::panels::font_panel(ui),
        ),
        InputPopupPanel::Align => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-align",
            ui.now_t("tb-align"),
            super::panels::alignment_panel(ui),
        ),
        InputPopupPanel::Stroke => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-stroke",
            ui.now_t("tb-stroke"),
            super::panels::stroke_panel(ui),
        ),
        InputPopupPanel::Ruby => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-ruby",
            ui.now_t("tb-ruby"),
            super::panels::ruby_panel(ui),
        ),
        InputPopupPanel::CheatSheet => super::top_bar::overlay_card_shell(
            ui,
            "input-popup-cheatsheet",
            ui.now_t("tb-cheatsheet"),
            super::cheat_sheet::cheat_sheet(ui),
        ),
        InputPopupPanel::MoreTools => super::toolbar::more_tools_card(ui),
        InputPopupPanel::Appearance => super::top_bar::appearance_card(ui),
        InputPopupPanel::Output => super::top_bar::live_windows_card(ui),
        InputPopupPanel::QuickSettings => super::quick_settings::card(ui),
        InputPopupPanel::Mode => super::top_bar::mode_card(ui),
        InputPopupPanel::Character => super::top_bar::character_card(ui),
    }
}

const UNLATCHED: u8 = u8::MAX;

fn encode_panel(panel: InputPopupPanel) -> u8 {
    match panel {
        InputPopupPanel::None => 0,
        InputPopupPanel::Stickers => 1,
        InputPopupPanel::Phrases => 2,
        InputPopupPanel::Effects => 3,
        InputPopupPanel::VoiceOptions => 4,
        InputPopupPanel::Color => 5,
        InputPopupPanel::Size => 6,
        InputPopupPanel::Font => 7,
        InputPopupPanel::Align => 8,
        InputPopupPanel::Stroke => 9,
        InputPopupPanel::Ruby => 10,
        InputPopupPanel::CheatSheet => 11,
        InputPopupPanel::MoreTools => 12,
        InputPopupPanel::Appearance => 13,
        InputPopupPanel::Output => 14,
        InputPopupPanel::QuickSettings => 15,
        InputPopupPanel::Mode => 16,
        InputPopupPanel::Character => 17,
        InputPopupPanel::Playbook => 18,
    }
}

fn decode_panel(raw: u8) -> Option<InputPopupPanel> {
    match raw {
        0 => Some(InputPopupPanel::None),
        1 => Some(InputPopupPanel::Stickers),
        2 => Some(InputPopupPanel::Phrases),
        3 => Some(InputPopupPanel::Effects),
        4 => Some(InputPopupPanel::VoiceOptions),
        5 => Some(InputPopupPanel::Color),
        6 => Some(InputPopupPanel::Size),
        7 => Some(InputPopupPanel::Font),
        8 => Some(InputPopupPanel::Align),
        9 => Some(InputPopupPanel::Stroke),
        10 => Some(InputPopupPanel::Ruby),
        11 => Some(InputPopupPanel::CheatSheet),
        12 => Some(InputPopupPanel::MoreTools),
        13 => Some(InputPopupPanel::Appearance),
        14 => Some(InputPopupPanel::Output),
        15 => Some(InputPopupPanel::QuickSettings),
        16 => Some(InputPopupPanel::Mode),
        17 => Some(InputPopupPanel::Character),
        18 => Some(InputPopupPanel::Playbook),
        _ => None,
    }
}

/// Wraps `trigger` in a NanaUI [`Popover`] driven by [`Ui::input_popup`].
///
/// The inner content is lazily mounted on first open and latched across close
/// transitions so NanaUI's exit animation plays without blanking the surface.
pub(super) fn anchored_popover(
    ui: Ui,
    primary: InputPopupPanel,
    label: String,
    placement: PopoverPlacement,
    alignment: PopoverAlignment,
    trigger: AnyView,
    matches_panel: impl Fn(InputPopupPanel) -> bool + Send + Sync + Copy + 'static,
    active_panel: impl Fn(InputPopupPanel) -> InputPopupPanel + Send + Sync + Copy + 'static,
) -> AnyView {
    let latch = Arc::new(AtomicU8::new(UNLATCHED));
    let active = computed(move || {
        let cur = crate::ui::effective_input_popup(ui);
        (!ui.close_prompt_open.get() && matches_panel(cur)).then(|| active_panel(cur))
    });

    let body = dynamic(
        move || {
            let panel = if let Some(next) = active.get() {
                latch.store(encode_panel(next), Ordering::Relaxed);
                Some(next)
            } else {
                decode_panel(latch.load(Ordering::Relaxed))
            };
            (panel, ui.locale.get())
        },
        move |(panel, _)| {
            let Some(panel) = *panel else {
                return widget(Stack::row(0.0)).into_any();
            };
            let initial_h = (popover_height(panel, ui.input_height.get_untracked(), placement)
                - 2.0 * POPOVER_BORDER_INSET)
                .max(0.0);
            widget(
                kit::corner(
                    Stack::column(0.0).width(LengthSpec::Fill),
                    POPOVER_INNER_RADIUS,
                )
                .with_layout(move |l| {
                    l.height = Some(LengthSpec::Px(initial_h));
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.min_height = Some(LengthSpec::Px(0.0));
                    l.overflow_x = OverflowSpec::Hidden;
                    l.overflow_y = OverflowSpec::Hidden;
                }),
            )
            .bind(move |s: &mut Stack| {
                if active.get().is_some() {
                    let h = (popover_height(panel, ui.input_height.get(), placement)
                        - 2.0 * POPOVER_BORDER_INSET)
                        .max(0.0);
                    let current_h = match s.node_style().layout.height {
                        Some(LengthSpec::Px(v)) => Some(v),
                        _ => None,
                    };
                    if current_h.is_none_or(|v| (v - h).abs() > 0.5) {
                        s.layout_mut().height = Some(LengthSpec::Px(h));
                    }
                }
            })
            .children(panel_content(ui, panel))
            .into_any()
        },
    );

    let initial_width = popover_width(primary, ui.input_width.get_untracked());
    on_mount(|cx| {
        // Drain NanaUI's deferred `Popover` child reprojection (queued before
        // `install_view_parts` registered the component) so `trigger_content` is
        // registered on `MenuSurfaceVisual` before the first style-resolution pass.
        let _ = cx.commit_mutations(MutationQueue::new());
    });
    widget(
        Popover::new()
            .trigger(label)
            .placement(placement)
            .alignment(alignment)
            .gap(POPOVER_GAP)
            .padding(POPOVER_BORDER_INSET)
            .compact_trigger(true)
            .bare_trigger(true)
            .width(initial_width),
    )
    .trigger(trigger)
    .bind(move |p: &mut Popover| {
        let current = active.get();
        let open = current.is_some();
        if p.open != open {
            p.open = open;
        }
        if let Some(panel) = current {
            let w = popover_width(panel, ui.input_width.get());
            if (p.width - w).abs() > 0.5 {
                p.width = w;
            }
        }
    })
    .on_cx(move |_, e: &PopoverToggled, cx| {
        let cur = ui.input_popup.get_untracked();
        if e.open && !matches_panel(cur) {
            primary.show(ui, cx);
        } else if !e.open && matches_panel(cur) {
            InputPopupPanel::None.show(ui, cx);
        }
    })
    .on_cx(move |_, _: &PopoverClosed, cx| {
        if matches_panel(ui.input_popup.get_untracked()) {
            InputPopupPanel::None.show(ui, cx);
        }
    })
    .children(body)
    .into_any()
}

/// Convenience wrapper for a [`Popover`] bound to a single [`InputPopupPanel`].
pub(super) fn single_popover(
    ui: Ui,
    panel: InputPopupPanel,
    label: String,
    placement: PopoverPlacement,
    alignment: PopoverAlignment,
    trigger: AnyView,
) -> AnyView {
    anchored_popover(
        ui,
        panel,
        label,
        placement,
        alignment,
        trigger,
        move |cur| cur == panel,
        move |_| panel,
    )
}
