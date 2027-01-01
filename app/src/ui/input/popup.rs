//! In-window anchored [`Popover`] hosts for the Input Workbench panels.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, computed, dynamic, on_mount, widget};
use nana_ui::runtime::{
    Activate, IconButton, MutationQueue, NodeStyle, Popover, PopoverAlignment, PopoverClosed,
    PopoverPlacement, PopoverToggled, SemanticPaint, Stack,
};
use nana_ui_core::{LengthSpec, OverflowSpec, SemanticColorRole};

use super::Ui;
use super::top_bar::{CARD_HEAD_H, CardHead, card_frame, head_action, overlay_card_shell};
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

/// Applies [`kit::FramePaint::CHOSEN`] for active popup triggers: the
/// accent wash steps up under the pointer and when pressed, with the hairline
/// following the fill so no accent outline appears.
pub(in crate::ui) fn apply_active_frame(style: &mut NodeStyle) {
    kit::FramePaint::CHOSEN.apply(style);
    let wash = |role| SemanticPaint {
        background: Some(role),
        border: Some(role),
        foreground: Some(SemanticColorRole::AccentOnSoft),
        ..SemanticPaint::default()
    };
    let hovered = wash(SemanticColorRole::AccentSoftHover);
    let pressed = wash(SemanticColorRole::AccentSoftPressed);
    style.interaction.hovered = hovered;
    style.interaction.pressed = pressed;
    style.interaction.selected = wash(SemanticColorRole::AccentSoft);
    style.interaction.selected_hovered = hovered;
    style.interaction.selected_pressed = pressed;
}

/// Synchronizes an [`IconButton`] popup trigger's expanded/selected state.
/// An open trigger is simply `selected`, painted by NanaUI's own selected
/// recipe; only an onboarding highlight paints its own style and ring.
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
    let from_style = !active && extra_highlight;
    if from_style {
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

/// Effective maximum popover height clamped within the Input window's available vertical room.
pub(super) fn popover_max_height(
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
    let available_h = (input_h - reserved).max(POPOVER_MIN_HEIGHT);
    (panel.size().1 + head_allowance(panel)).min(available_h)
}

/// Room a panel's [`CardHead`] takes on top of the body its size was
/// chosen for: every card has one but the mode switch.
fn head_allowance(panel: InputPopupPanel) -> f32 {
    match panel {
        InputPopupPanel::None | InputPopupPanel::Playbook | InputPopupPanel::Mode => 0.0,
        _ => CARD_HEAD_H,
    }
}

/// The head of a toolbar panel: the tool's glyph and name and, when it was
/// reached through "More tools", the way back there.
fn tool_head(ui: Ui, panel: InputPopupPanel) -> CardHead {
    let (glyph, title) = match panel {
        InputPopupPanel::Stickers => (ti::STICKER, "dock-stickers"),
        InputPopupPanel::Effects => (ti::SPARKLES, "wb-effects"),
        InputPopupPanel::Color => (ti::COLOR_SWATCH, "tb-color"),
        InputPopupPanel::Size => (ti::TEXT_SIZE, "tb-size"),
        InputPopupPanel::Font => (ti::TYPOGRAPHY, "tb-font"),
        InputPopupPanel::Align => (ti::ALIGN_CENTER, "tb-align"),
        InputPopupPanel::Stroke => (ti::BORDER_OUTER, "tb-stroke"),
        InputPopupPanel::Ruby => (ti::LANGUAGE_HIRAGANA, "tb-ruby"),
        InputPopupPanel::CheatSheet => (ti::HELP, "tb-cheatsheet"),
        _ => (ti::DOTS, "tb-more"),
    };
    let mut head = CardHead::new(glyph, ui.now_t(title));
    if panel == InputPopupPanel::Stickers {
        head = head.action(
            widget(kit::icon_button_small(
                ti::PHOTO_PLUS,
                ui.now_t("tb-image"),
                true,
            ))
            .key("input-popup-sticker-image")
            .bind(move |b: &mut IconButton| b.disabled = crate::ui::sources::plain_text_only(ui))
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(Msg::PickFile(crate::msg::FileTarget::InsertImage));
            })
            .into_any(),
        );
    }
    let layout = super::toolbar::ToolbarLayout::for_width(ui.input.toolbar_width.get_untracked());
    if !layout.overflows_panel(panel) {
        return head;
    }
    let label = ui.now_t("tb-more-back");
    head.back(
        widget(kit::icon_button_small(ti::ARROW_LEFT, label, true))
            .key("input-popup-more-back")
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::MoreTools.show(cx);
            }),
    )
}

/// A card whose body scrolls itself (the sticker grid, the effects list).
fn authoring_popup_shell(
    ui: Ui,
    key: &'static str,
    panel: InputPopupPanel,
    body: AnyView,
) -> AnyView {
    let body_wrap = widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_step(inset::step::CARD, inset::step::PANEL)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
            }),
    )
    .children(body);
    card_frame(key, tool_head(ui, panel), body_wrap.into_any())
}

/// A toolbar panel's card, headed by its tool.
fn tool_shell(ui: Ui, key: &'static str, panel: InputPopupPanel, body: AnyView) -> AnyView {
    overlay_card_shell(key, tool_head(ui, panel), body)
}

/// Content view for an anchored [`InputPopupPanel`].
pub(super) fn panel_content(ui: Ui, panel: InputPopupPanel) -> AnyView {
    match panel {
        InputPopupPanel::None | InputPopupPanel::Playbook => widget(Stack::row(0.0)).into_any(),
        InputPopupPanel::ChatFilter => overlay_card_shell(
            "input-popup-chat-filter",
            CardHead::new(ti::FILTER, ui.now_t("chat-filter"))
                .action(head_action(
                    "input-chat-filter-clear",
                    ti::TRASH,
                    ui.now_t("chat-clear"),
                    false,
                    || Msg::Chat(crate::msg::ChatMsg::Clear),
                ))
                .settings(
                    "input-chat-filter-connect",
                    ui.now_t("wb-chat-connect-platform"),
                    || {
                        Msg::Window(WindowMsg::SettingsTarget {
                            route: crate::ui::settings::SettingsRoute::DanmakuHistory(
                                crate::ui::settings::DanmakuHistoryTab::Platforms,
                            ),
                            advanced: false,
                        })
                    },
                ),
            super::super::danmaku::filters_body(ui),
        ),
        InputPopupPanel::Stickers => authoring_popup_shell(
            ui,
            "input-popup-stickers",
            panel,
            super::stickers::panel(ui),
        ),
        InputPopupPanel::Phrases => super::workspace::phrases(ui),
        InputPopupPanel::Effects => {
            authoring_popup_shell(ui, "input-popup-effects", panel, super::controls::panel(ui))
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
            let head = CardHead::new(ti::MICROPHONE, ui.now_t("speech-options")).settings(
                "input-voice-open-settings",
                ui.now_t("speech-settings"),
                || {
                    Msg::Window(WindowMsg::SettingsTarget {
                        route: crate::ui::settings::SettingsRoute::AssetsVoice(
                            crate::ui::settings::AssetsVoiceTab::Voice,
                        ),
                        advanced: false,
                    })
                },
            );
            overlay_card_shell("input-popup-voice-options", head, body)
        }
        InputPopupPanel::Color => tool_shell(
            ui,
            "input-popup-color",
            panel,
            super::panels::color_panel(ui),
        ),
        InputPopupPanel::Size => {
            tool_shell(ui, "input-popup-size", panel, super::panels::size_panel(ui))
        }
        InputPopupPanel::Font => {
            tool_shell(ui, "input-popup-font", panel, super::panels::font_panel(ui))
        }
        InputPopupPanel::Align => tool_shell(
            ui,
            "input-popup-align",
            panel,
            super::panels::alignment_panel(ui),
        ),
        InputPopupPanel::Stroke => tool_shell(
            ui,
            "input-popup-stroke",
            panel,
            super::panels::stroke_panel(ui),
        ),
        InputPopupPanel::Ruby => {
            tool_shell(ui, "input-popup-ruby", panel, super::panels::ruby_panel(ui))
        }
        InputPopupPanel::CheatSheet => tool_shell(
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
        InputPopupPanel::Output => super::top_bar::live_output_card(ui),
        InputPopupPanel::Lyrics => super::top_bar::lyrics_card(ui),
        InputPopupPanel::Script => super::cards::script_card(ui),
        InputPopupPanel::Scene => super::cards::scene_card(ui),
        InputPopupPanel::History => super::cards::history_card(ui),
        InputPopupPanel::Danmaku => super::cards::danmaku_card(ui),
        InputPopupPanel::QuickSettings => super::quick_settings::card(ui),
        InputPopupPanel::Mode => super::top_bar::mode_card(ui),
        InputPopupPanel::Character => super::top_bar::character_card(ui),
    }
}

const UNLATCHED: u8 = u8::MAX;

fn encode_panel(panel: InputPopupPanel) -> u8 {
    panel as u8
}

fn decode_panel(raw: u8) -> Option<InputPopupPanel> {
    InputPopupPanel::ALL.get(usize::from(raw)).copied()
}

fn panel_scope_key(panel: InputPopupPanel) -> &'static str {
    match panel {
        InputPopupPanel::None => "input-popup-panel-none",
        InputPopupPanel::Playbook => "input-popup-panel-playbook",
        InputPopupPanel::ChatFilter => "input-popup-panel-chat-filter",
        InputPopupPanel::Stickers => "input-popup-panel-stickers",
        InputPopupPanel::Phrases => "input-popup-panel-phrases",
        InputPopupPanel::Effects => "input-popup-panel-effects",
        InputPopupPanel::VoiceOptions => "input-popup-panel-voice-options",
        InputPopupPanel::Color => "input-popup-panel-color",
        InputPopupPanel::Size => "input-popup-panel-size",
        InputPopupPanel::Font => "input-popup-panel-font",
        InputPopupPanel::Align => "input-popup-panel-align",
        InputPopupPanel::Stroke => "input-popup-panel-stroke",
        InputPopupPanel::Ruby => "input-popup-panel-ruby",
        InputPopupPanel::CheatSheet => "input-popup-panel-cheatsheet",
        InputPopupPanel::MoreTools => "input-popup-panel-more-tools",
        InputPopupPanel::Appearance => "input-popup-panel-appearance",
        InputPopupPanel::Output => "input-popup-panel-output",
        InputPopupPanel::Lyrics => "input-popup-panel-lyrics",
        InputPopupPanel::Script => "input-popup-panel-script",
        InputPopupPanel::Scene => "input-popup-panel-scene",
        InputPopupPanel::History => "input-popup-panel-history",
        InputPopupPanel::Danmaku => "input-popup-panel-danmaku",
        InputPopupPanel::QuickSettings => "input-popup-panel-quick-settings",
        InputPopupPanel::Mode => "input-popup-panel-mode",
        InputPopupPanel::Character => "input-popup-panel-character",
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
                ui.chrome.locale.get(),
                more_layout,
                ui.chrome(),
                ui.display.skin.with(|s| Arc::as_ptr(s) as usize),
                ui.chrome.settings.with(|s| s.hotkeys.input.clone()),
            )
        },
        move |(panel, _, _, _, _, _)| {
            let Some(panel) = *panel else {
                return widget(Stack::row(0.0)).into_any();
            };
            let initial_max_h = (popover_max_height(panel, ui, placement, false)
                - 2.0 * POPOVER_BORDER_INSET)
                .max(0.0);
            widget(
                kit::corner(
                    Stack::column(0.0).width(LengthSpec::Fill),
                    POPOVER_INNER_RADIUS,
                )
                .with_layout(move |l| {
                    l.max_height = Some(LengthSpec::Px(initial_max_h));
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.min_height = Some(LengthSpec::Px(0.0));
                    l.overflow_x = OverflowSpec::Hidden;
                    l.overflow_y = OverflowSpec::Hidden;
                }),
            )
            .key("input-popover-inner")
            .bind(move |s: &mut Stack| {
                if active.get().is_some() {
                    let max_h = (popover_max_height(panel, ui, placement, true)
                        - 2.0 * POPOVER_BORDER_INSET)
                        .max(0.0);
                    let current_max_h = match s.node_style().layout.max_height {
                        Some(LengthSpec::Px(v)) => Some(v),
                        _ => None,
                    };
                    if current_max_h.is_none_or(|v| (v - max_h).abs() > 0.5) {
                        s.layout_mut().max_height = Some(LengthSpec::Px(max_h));
                    }
                }
            })
            .children(
                widget(Stack::column(0.0).width(LengthSpec::Fill).with_layout(|l| {
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.min_height = Some(LengthSpec::Px(0.0));
                    l.flex_shrink = Some(1.0);
                }))
                .key(panel_scope_key(panel))
                .children(panel_content(ui, panel)),
            )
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
            primary.show(cx);
        } else if !e.open && matched {
            InputPopupPanel::None.show(cx);
        }
    })
    .on_cx(move |_, _: &PopoverClosed, cx| {
        if map_panel(ui.input.popup.get_untracked()).is_some() {
            InputPopupPanel::None.show(cx);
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
