//! In-window anchored [`Popover`] hosts for the Input Workbench panels.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use nana_ui::ButtonKind;
use nana_ui::runtime::view::{AnyView, IntoView, computed, dynamic, on_mount, widget};
use nana_ui::runtime::{
    Activate, Button, IconButton, MutationQueue, NodeStyle, Popover, PopoverAlignment,
    PopoverClosed, PopoverPlacement, PopoverToggled, SemanticPaint, Stack,
};
use nana_ui_core::{AlignSpec, ControlSize, LengthSpec, OverflowSpec, SemanticColorRole};

use super::Ui;
use crate::msg::{Msg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{self, gap, inset};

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
const POPOVER_MIN_HEIGHT: f32 = 140.0;
/// Vertical room reserved above/below anchored popovers for title bar, footer, or toolbar.
const POPOVER_TOP_CLEARANCE: f32 = 56.0;
const POPOVER_FOOTER_CLEARANCE: f32 = 60.0;
const POPOVER_TOOLBAR_CLEARANCE: f32 = 150.0;

/// Returns `true` while `panel` is the active Input popup and the close-guard dialog is closed.
pub(in crate::ui) fn is_panel_active(ui: Ui, panel: InputPopupPanel) -> bool {
    !ui.input.close_prompt_open.get() && crate::ui::effective_input_popup(ui) == panel
}

/// Applies [`kit::FramePaint::CHOSEN`] for active popup triggers while keeping
/// subtle hover and press feedback.
pub(in crate::ui) fn apply_active_frame(style: &mut NodeStyle) {
    kit::FramePaint::CHOSEN.apply(style);
    let hovered = SemanticPaint {
        background: Some(SemanticColorRole::AccentSoftHover),
        border: Some(SemanticColorRole::Accent),
        foreground: Some(SemanticColorRole::AccentOnSoft),
        ..SemanticPaint::default()
    };
    let pressed = SemanticPaint {
        background: Some(SemanticColorRole::AccentSoftPressed),
        border: Some(SemanticColorRole::Accent),
        foreground: Some(SemanticColorRole::AccentOnSoft),
        ..SemanticPaint::default()
    };
    let selected = SemanticPaint {
        background: Some(SemanticColorRole::AccentSoft),
        border: Some(SemanticColorRole::Accent),
        foreground: Some(SemanticColorRole::AccentOnSoft),
        ..SemanticPaint::default()
    };
    style.interaction.hovered = hovered;
    style.interaction.pressed = pressed;
    style.interaction.selected = selected;
    style.interaction.selected_hovered = hovered;
    style.interaction.selected_pressed = pressed;
}

/// Synchronizes an [`IconButton`] popup trigger's expanded/selected state and active frame style.
pub(in crate::ui) fn sync_icon_trigger_active(
    button: &mut IconButton,
    active: bool,
    base: &NodeStyle,
    extra_highlight: bool,
) {
    if button.expanded != Some(active) {
        button.expanded = Some(active);
    }
    if button.selected != active {
        button.selected = active;
    }
    let mut style = base.clone();
    let from_style = active || extra_highlight;
    if active {
        apply_active_frame(&mut style);
    } else if extra_highlight {
        kit::FramePaint::CHOSEN.apply(&mut style);
        style = style.ring(SemanticColorRole::Accent, super::onboarding::COACH_RING);
    }
    if button.colors_from_style != from_style {
        button.colors_from_style = from_style;
    }
    if button.style != style {
        button.style = style;
    }
}

/// Effective popover width clamped within the Input window's width.
pub(super) fn popover_width(panel: InputPopupPanel, input_w: f32) -> f32 {
    let max_w = (input_w - 2.0 * POPOVER_VIEWPORT_INSET).max(POPOVER_MIN_WIDTH);
    panel.size().0.min(max_w)
}

/// Effective popover height clamped within the Input window's available vertical room.
pub(super) fn popover_height(
    panel: InputPopupPanel,
    ui: Ui,
    placement: PopoverPlacement,
    tracked: bool,
) -> f32 {
    let input_h = if tracked {
        ui.input.height.get()
    } else {
        ui.input.height.get_untracked()
    };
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
    let preferred = if panel == InputPopupPanel::MoreTools {
        let toolbar_w = if tracked {
            ui.input.toolbar_width.get()
        } else {
            ui.input.toolbar_width.get_untracked()
        };
        super::toolbar::more_tools_height(super::toolbar::ToolbarLayout::for_width(toolbar_w))
    } else {
        panel.size().1
    };
    preferred.min(max_h)
}

fn authoring_popup_shell(key: &'static str, body: AnyView) -> AnyView {
    let body_wrap = widget(
        Stack::fill_column(0.0)
            .padding_step(inset::step::CARD, inset::step::PANEL)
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
    .children(body_wrap)
    .into_any()
}

fn overflow_subpanel_shell(
    ui: Ui,
    key: &'static str,
    panel: InputPopupPanel,
    body: AnyView,
) -> AnyView {
    let layout = super::toolbar::ToolbarLayout::for_width(ui.input.toolbar_width.get_untracked());
    if !layout.overflows_panel(panel) {
        return super::top_bar::overlay_card_shell(key, body);
    }
    let back_bar = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::CARD, inset::step::CHIP_Y)
            .align(AlignSpec::Center),
    )
    .children(
        widget(
            Button::new(ui.now_t("tb-more-back"))
                .icon(nana_ui::icons_tabler::ARROW_LEFT)
                .icon_size(crate::ui::kit::icon::SM)
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small),
        )
        .key("input-popup-more-back")
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::MoreTools.show(ui, cx);
        }),
    );
    let inner = super::top_bar::overlay_card_shell(key, body);
    widget(
        Stack::fill_column(0.0)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
            }),
    )
    .children((back_bar, kit::rule(), inner))
    .into_any()
}

/// Content view for an anchored [`InputPopupPanel`].
pub(super) fn panel_content(ui: Ui, panel: InputPopupPanel) -> AnyView {
    match panel {
        InputPopupPanel::None | InputPopupPanel::Playbook => widget(Stack::row(0.0)).into_any(),
        InputPopupPanel::ChatFilter => super::top_bar::overlay_card_shell(
            "input-popup-chat-filter",
            super::super::danmaku::filters_body(ui),
        ),
        InputPopupPanel::Stickers => {
            authoring_popup_shell("input-popup-stickers", super::stickers::panel(ui))
        }
        InputPopupPanel::Phrases => super::workspace::phrases(ui),
        InputPopupPanel::Effects => {
            authoring_popup_shell("input-popup-effects", super::controls::panel(ui))
        }
        InputPopupPanel::VoiceOptions => {
            let body = widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill),
            )
            .children((
                crate::ui::speech::mode(ui),
                crate::ui::speech::resume_only_action(ui),
            ))
            .into_any();
            let footer = widget(Stack::row(0.0).width(LengthSpec::Fill))
                .children((
                    kit::spacer(),
                    widget(
                        Button::new(ui.now_t("speech-settings"))
                            .icon(nana_ui::icons_tabler::EXTERNAL_LINK)
                            .icon_size(crate::ui::kit::icon::SM)
                            .kind(ButtonKind::Ghost)
                            .size(ControlSize::Small),
                    )
                    .key("input-voice-open-settings")
                    .on_cx(move |_, _: &Activate, cx| {
                        InputPopupPanel::None.show(ui, cx);
                        cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                            page: crate::ui::settings::Page::AssetsVoice,
                            subtab: 1,
                            advanced: false,
                        }));
                    }),
                ))
                .into_any();
            super::top_bar::overlay_card_shell_with_footer(
                "input-popup-voice-options",
                body,
                Some(footer),
            )
        }
        InputPopupPanel::Color => {
            super::top_bar::overlay_card_shell("input-popup-color", super::panels::color_panel(ui))
        }
        InputPopupPanel::Size => {
            super::top_bar::overlay_card_shell("input-popup-size", super::panels::size_panel(ui))
        }
        InputPopupPanel::Font => {
            overflow_subpanel_shell(ui, "input-popup-font", panel, super::panels::font_panel(ui))
        }
        InputPopupPanel::Align => overflow_subpanel_shell(
            ui,
            "input-popup-align",
            panel,
            super::panels::alignment_panel(ui),
        ),
        InputPopupPanel::Stroke => overflow_subpanel_shell(
            ui,
            "input-popup-stroke",
            panel,
            super::panels::stroke_panel(ui),
        ),
        InputPopupPanel::Ruby => {
            overflow_subpanel_shell(ui, "input-popup-ruby", panel, super::panels::ruby_panel(ui))
        }
        InputPopupPanel::CheatSheet => overflow_subpanel_shell(
            ui,
            "input-popup-cheatsheet",
            panel,
            super::cheat_sheet::cheat_sheet(ui),
        ),
        InputPopupPanel::MoreTools => super::toolbar::more_tools_card(
            ui,
            super::toolbar::ToolbarLayout::for_width(ui.input.toolbar_width.get_untracked()),
        ),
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
        InputPopupPanel::ChatFilter => 19,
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
        19 => Some(InputPopupPanel::ChatFilter),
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
    map_panel: impl Fn(InputPopupPanel) -> Option<InputPopupPanel> + Send + Sync + Copy + 'static,
) -> AnyView {
    let latch = Arc::new(AtomicU8::new(UNLATCHED));
    let active = computed(move || {
        (!ui.input.close_prompt_open.get())
            .then(|| map_panel(crate::ui::effective_input_popup(ui)))
            .flatten()
    });

    let body = dynamic(
        move || {
            let panel = if let Some(next) = active.get() {
                latch.store(encode_panel(next), Ordering::Relaxed);
                Some(next)
            } else {
                decode_panel(latch.load(Ordering::Relaxed))
            };
            let more_layout = panel.and_then(|p| {
                let layout = super::toolbar::ToolbarLayout::for_width(ui.input.toolbar_width.get());
                (p == InputPopupPanel::MoreTools || layout.overflows_panel(p)).then_some(layout)
            });
            (
                panel,
                ui.locale.get(),
                more_layout,
                ui.chrome(),
                ui.skin.with(|s| Arc::as_ptr(s) as usize),
                ui.settings.with(|s| s.hotkeys.input.clone()),
            )
        },
        move |(panel, _, _, _, _, _)| {
            let Some(panel) = *panel else {
                return widget(Stack::row(0.0)).into_any();
            };
            let initial_h =
                (popover_height(panel, ui, placement, false) - 2.0 * POPOVER_BORDER_INSET).max(0.0);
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
            .key("input-popover-inner")
            .bind(move |s: &mut Stack| {
                if active.get().is_some() {
                    let h = (popover_height(panel, ui, placement, true)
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

    let initial_width = popover_width(primary, ui.input.width.get_untracked());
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
            .viewport_inset(POPOVER_VIEWPORT_INSET)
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
            let w = popover_width(panel, ui.input.width.get());
            if (p.width - w).abs() > 0.5 {
                p.width = w;
            }
        }
    })
    .on_cx(move |_, e: &PopoverToggled, cx| {
        let matched = map_panel(ui.input.popup.get_untracked()).is_some();
        if e.open && !matched {
            primary.show(ui, cx);
        } else if !e.open && matched {
            InputPopupPanel::None.show(ui, cx);
        }
    })
    .on_cx(move |_, _: &PopoverClosed, cx| {
        if map_panel(ui.input.popup.get_untracked()).is_some() {
            InputPopupPanel::None.show(ui, cx);
        }
    })
    .children(body)
    .into_any()
}

/// Convenience wrapper for a [`Popover`] bound to a single [`InputPopupPanel`].
pub(in crate::ui) fn single_popover(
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
        move |cur| (cur == panel).then_some(panel),
    )
}
