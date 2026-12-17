use nana_ui::runtime::{PopoverAlignment, PopoverPlacement};

use super::panels::color_face;
use super::*;
use crate::ui::InputPopupPanel;
use crate::windows::TOOLBAR_H;

/// Toolbar glyphs: one size for every tool, centred in a 28px target.
pub(super) const GLYPH: f32 = 14.0;
/// Icon-button hit target.
pub(super) const TARGET: f32 = 28.0;
/// Width of the voice options chevron half of the voice split button.
const VOICE_OPTIONS_W: f32 = 26.0;
/// Width of [`crate::ui::kit::vrule`] (`1px` hairline + `gap::TIGHT` on each side).
const VRULE_W: f32 = kit::HAIRLINE + 2.0 * gap::TIGHT;
/// Combined width of the voice toggle + divider + options chevron split button.
const VOICE_SPLIT_W: f32 = TARGET + kit::HAIRLINE + VOICE_OPTIONS_W;
/// Subpixel slack reserved when fitting tools into the measured toolbar width.
const FIT_MARGIN: f32 = 2.0;

/// Toolbar tools that move between the main bar and [`InputPopupPanel::MoreTools`]
/// depending on available toolbar width, ordered from first-to-appear (leftmost)
/// to last-to-appear (rightmost).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OverflowTool {
    Italic,
    Underline,
    Strike,
    Font,
    Align,
    Stroke,
    Ruby,
    ClearFormat,
    CheatSheet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OverflowGroup {
    Inline,
    Typo,
    Sheet,
}

#[derive(Debug, Clone, Copy)]
enum OverflowAction {
    Toggle {
        tool: fn() -> Tool,
        hotkey: Option<InputKey>,
        active: fn(&RichSelectionAttrs) -> bool,
    },
    ClearFormat,
    Popup {
        panel: InputPopupPanel,
        alignment: PopoverAlignment,
    },
}

#[derive(Debug, Clone, Copy)]
struct OverflowSpec {
    tool: OverflowTool,
    icon: nana_ui::runtime::Icon,
    label_key: &'static str,
    tb_key: &'static str,
    more_key: &'static str,
    group: OverflowGroup,
    action: OverflowAction,
}

const OVERFLOW_SPECS: [OverflowSpec; 9] = [
    OverflowSpec {
        tool: OverflowTool::Italic,
        icon: ti::ITALIC,
        label_key: "tb-italic",
        tb_key: "input-tb-italic",
        more_key: "input-more-italic",
        group: OverflowGroup::Inline,
        action: OverflowAction::Toggle {
            tool: || Tool::Italic,
            hotkey: Some(InputKey::Italic),
            active: is_italic,
        },
    },
    OverflowSpec {
        tool: OverflowTool::Underline,
        icon: ti::UNDERLINE,
        label_key: "tb-underline",
        tb_key: "input-tb-underline",
        more_key: "input-more-underline",
        group: OverflowGroup::Inline,
        action: OverflowAction::Toggle {
            tool: || Tool::Underline,
            hotkey: Some(InputKey::Underline),
            active: is_underline,
        },
    },
    OverflowSpec {
        tool: OverflowTool::Strike,
        icon: ti::STRIKETHROUGH,
        label_key: "tb-strike",
        tb_key: "input-tb-strike",
        more_key: "input-more-strike",
        group: OverflowGroup::Inline,
        action: OverflowAction::Toggle {
            tool: || Tool::Strike,
            hotkey: None,
            active: is_strike,
        },
    },
    OverflowSpec {
        tool: OverflowTool::Font,
        icon: ti::TYPOGRAPHY,
        label_key: "tb-font",
        tb_key: "input-tb-font",
        more_key: "input-more-font",
        group: OverflowGroup::Typo,
        action: OverflowAction::Popup {
            panel: InputPopupPanel::Font,
            alignment: PopoverAlignment::Center,
        },
    },
    OverflowSpec {
        tool: OverflowTool::Align,
        icon: ti::ALIGN_CENTER,
        label_key: "tb-align",
        tb_key: "input-tb-align",
        more_key: "input-more-align",
        group: OverflowGroup::Typo,
        action: OverflowAction::Popup {
            panel: InputPopupPanel::Align,
            alignment: PopoverAlignment::Center,
        },
    },
    OverflowSpec {
        tool: OverflowTool::Stroke,
        icon: ti::BORDER_OUTER,
        label_key: "tb-stroke",
        tb_key: "input-tb-stroke",
        more_key: "input-more-stroke",
        group: OverflowGroup::Typo,
        action: OverflowAction::Popup {
            panel: InputPopupPanel::Stroke,
            alignment: PopoverAlignment::Center,
        },
    },
    OverflowSpec {
        tool: OverflowTool::Ruby,
        icon: ti::LANGUAGE_HIRAGANA,
        label_key: "tb-ruby",
        tb_key: "input-tb-ruby",
        more_key: "input-more-ruby",
        group: OverflowGroup::Typo,
        action: OverflowAction::Popup {
            panel: InputPopupPanel::Ruby,
            alignment: PopoverAlignment::Center,
        },
    },
    OverflowSpec {
        tool: OverflowTool::ClearFormat,
        icon: ti::CLEAR_FORMATTING,
        label_key: "tb-clear-format",
        tb_key: "input-tb-clear-format",
        more_key: "input-more-clear-format",
        group: OverflowGroup::Typo,
        action: OverflowAction::ClearFormat,
    },
    OverflowSpec {
        tool: OverflowTool::CheatSheet,
        icon: ti::HELP,
        label_key: "tb-cheatsheet",
        tb_key: "input-tb-cheatsheet",
        more_key: "input-more-cheatsheet",
        group: OverflowGroup::Sheet,
        action: OverflowAction::Popup {
            panel: InputPopupPanel::CheatSheet,
            alignment: PopoverAlignment::End,
        },
    },
];

impl OverflowTool {
    pub(super) const ALL: [Self; 9] = [
        Self::Italic,
        Self::Underline,
        Self::Strike,
        Self::Font,
        Self::Align,
        Self::Stroke,
        Self::Ruby,
        Self::ClearFormat,
        Self::CheatSheet,
    ];

    const fn spec(self) -> &'static OverflowSpec {
        &OVERFLOW_SPECS[self as usize]
    }

    pub(super) const fn popup_panel(self) -> Option<InputPopupPanel> {
        match self.spec().action {
            OverflowAction::Popup { panel, .. } => Some(panel),
            OverflowAction::Toggle { .. } | OverflowAction::ClearFormat => None,
        }
    }
}

/// Discrete responsive layout state for the composer toolbar.
///
/// `shown` is the prefix length of [`OverflowTool::ALL`] rendered directly on
/// the toolbar (`0..=OverflowTool::ALL.len()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ToolbarLayout {
    shown: usize,
}

impl ToolbarLayout {
    /// Minimum toolbar width required to display `shown` overflow tools without clipping.
    pub(super) fn required_width(shown: usize) -> f32 {
        let shown = shown.min(OverflowTool::ALL.len());
        // CheatSheet (index 8) replaces the 28px MoreTools trigger on the right edge.
        let extra_left = shown.min(OverflowTool::ALL.len() - 1);
        let dividers = 1 + usize::from(shown >= 1) + usize::from(shown >= 6);
        let children = 8 + 1 + extra_left + dividers;
        2.0 * inset::BAR_X
            + 7.0 * TARGET
            + VOICE_SPLIT_W
            + extra_left as f32 * TARGET
            + dividers as f32 * VRULE_W
            + (children - 1) as f32 * gap::HAIR
    }

    /// Select the widest [`ToolbarLayout`] whose tools fit inside `width`.
    pub(super) fn for_width(width: f32) -> Self {
        let width = if width.is_finite() { width } else { 0.0 };
        let shown = (0..=OverflowTool::ALL.len())
            .rev()
            .find(|&n| Self::required_width(n) + FIT_MARGIN <= width)
            .unwrap_or(0);
        Self { shown }
    }

    #[cfg(test)]
    pub(super) const fn shown(self) -> usize {
        self.shown
    }

    pub(super) const fn shows(self, tool: OverflowTool) -> bool {
        (tool as usize) < self.shown
    }

    pub(super) const fn has_overflow(self) -> bool {
        self.shown < OverflowTool::ALL.len()
    }

    pub(super) fn overflow_tools(self) -> &'static [OverflowTool] {
        &OverflowTool::ALL[self.shown..]
    }

    pub(super) fn overflows_panel(self, panel: InputPopupPanel) -> bool {
        self.overflow_tools()
            .iter()
            .any(|t| t.popup_panel() == Some(panel))
    }
}

/// A toolbar icon button: the shared glyph size in a 28px square, in the
/// toolbar ink, with its tooltip.
pub(super) fn tool_button(icon: nana_ui::runtime::Icon, label: String, tip: String) -> IconButton {
    // Large is the size whose glyph is GLYPH; the square stays 28px.
    let mut b = IconButton::new(icon, label)
        .size(ControlSize::Large)
        .with_tooltip(tip);
    b.style.square = Some(SquareSize::IconButton);
    b
}

/// "Bold · Ctrl+B": a tooltip with the tool's shortcut.
fn with_shortcut(label: String, keys: Option<&str>) -> String {
    match keys {
        Some(k) => format!("{label} · {k}"),
        None => label,
    }
}

/// An icon button with a tooltip that sends `msg()`.
pub(super) fn tool(
    ui: Ui,
    icon: nana_ui::runtime::Icon,
    label: &'static str,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    widget(tool_button(icon, ui.now_t(label), ui.now_t(label)))
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
        .into_any()
}

/// A toolbar toggle (bold, italic…) shown pressed while the whole selection
/// has the attribute; its tooltip names its shortcut.
fn toggle(
    ui: Ui,
    icon: nana_ui::runtime::Icon,
    label: &'static str,
    keys: Option<String>,
    tool_of: fn() -> Tool,
    pressed: fn(&RichSelectionAttrs) -> bool,
) -> AnyView {
    let editor = ui.editor;
    let chrome = ui.chrome;
    widget(tool_button(
        icon,
        chrome.now_t(label),
        with_shortcut(chrome.now_t(label), keys.as_deref()),
    ))
    .bind(move |b: &mut IconButton| {
        let on = editor.sel_attrs.with(pressed);
        if b.selected != on {
            b.selected = on;
        }
    })
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(act(tool_of())))
    .into_any()
}

fn is_bold(a: &RichSelectionAttrs) -> bool {
    !a.mixed.contains(RichAttrMask::WEIGHT) && a.style.shape.weight.is_some_and(|w| w >= 600)
}

fn is_italic(a: &RichSelectionAttrs) -> bool {
    !a.mixed.contains(RichAttrMask::ITALIC) && a.style.shape.italic == Some(true)
}

fn is_underline(a: &RichSelectionAttrs) -> bool {
    !a.mixed.contains(RichAttrMask::DECORATION)
        && a.style.paint.decoration.is_some_and(|d| d.underline)
}

fn is_strike(a: &RichSelectionAttrs) -> bool {
    !a.mixed.contains(RichAttrMask::DECORATION)
        && a.style.paint.decoration.is_some_and(|d| d.line_through)
}

/// A menu trigger's face: a [`tool_button`] that opens and closes `open`.
fn trigger_button(
    icon: nana_ui::runtime::Icon,
    label: String,
    open: Signal<bool>,
) -> nana_ui::runtime::view::El<IconButton> {
    opens(tool_button(icon, label.clone(), label), open)
}

/// `button` as the trigger of the popover `open` keeps.
fn opens(button: IconButton, open: Signal<bool>) -> nana_ui::runtime::view::El<IconButton> {
    widget(button).on(move |_: &Activate| {
        let next = !open.get_untracked();
        open.set(next);
    })
}

/// An action menu behind a toolbar glyph.
pub(super) fn menu(
    icon: nana_ui::runtime::Icon,
    label: String,
    open: Signal<bool>,
    items: Vec<AnyView>,
) -> AnyView {
    let mut menu = ActionMenu::new().trigger(label.clone()).bare_trigger(true);
    menu.popover.compact_trigger = true;
    widget(menu)
        .trigger(trigger_button(icon, label, open))
        .bind(move |m: &mut ActionMenu| m.popover.open = open.get())
        .on(move |e: &PopoverToggled| open.set(e.open))
        .on(move |_: &PopoverClosed| open.set(false))
        .children(items)
        .into_any()
}

/// Toggles an anchored [`Popover`] for [`crate::ui::InputPopupPanel`] above the toolbar.
fn popup_tool(
    ui: Ui,
    key: &'static str,
    icon: nana_ui::runtime::Icon,
    label_key: &'static str,
    target: InputPopupPanel,
    alignment: PopoverAlignment,
    coach: Option<super::onboarding::CoachTarget>,
) -> AnyView {
    let label = ui.now_t(label_key);
    let btn = tool_button(icon, label.clone(), label.clone());
    let tooltip = btn.tooltip.clone();
    let base_style = btn.style.clone();
    let selected =
        nana_ui::runtime::view::computed(move || super::popup::is_panel_active(ui, target));
    let face = widget(btn)
        .key(key)
        .bind(move |b: &mut IconButton| {
            let on = selected.get();
            let tip = if on { None } else { tooltip.clone() };
            if b.tooltip != tip {
                b.tooltip = tip;
            }
            let hl = coach.is_some_and(|c| super::onboarding::is_target(ui, c));
            super::popup::sync_icon_trigger_active(b, on, &base_style, hl);
        })
        .on_cx(move |_, _: &Activate, cx| {
            target.toggle(ui, cx);
        })
        .into_any();
    super::popup::single_popover(ui, target, label, PopoverPlacement::Top, alignment, face)
}

fn more_tools_toggle_row(
    ui: Ui,
    key_id: &'static str,
    icon: nana_ui::runtime::Icon,
    label_key: &'static str,
    active: impl Fn(Ui) -> bool + Send + Sync + 'static,
    msg: impl Fn() -> Msg + Send + Sync + 'static,
) -> AnyView {
    widget({
        let mut btn = Button::new("")
            .accessible_name(ui.now_t(label_key))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small);
        Arc::make_mut(&mut btn.style.layout).width = Some(LengthSpec::Fill);
        btn
    })
    .key(key_id)
    .children(
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            widget(IconGlyph::new(icon).size(icon::SM).decorative()),
            widget(
                Text::new(ui.now_t(label_key))
                    .decorative()
                    .style({
                        let mut st = Type::Label.style();
                        Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                        st
                    })
                    .truncating(),
            ),
            widget(Stack::spacer()),
            widget(
                IconGlyph::new(ti::CHECK)
                    .size(icon::SM)
                    .role(SemanticColorRole::AccentOnSoft)
                    .decorative(),
            )
            .visible(move || active(ui)),
        )),
    )
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(cx);
        cx.dispatch_program_all(msg());
    })
    .into_any()
}

/// Floating overflow card (`InputPopupPanel::MoreTools`) showing only the tools
/// that did not fit on the toolbar at the current width.
pub(super) fn more_tools_card(ui: Ui, layout: ToolbarLayout) -> AnyView {
    let jump_row = |key_id: &'static str,
                    icon: nana_ui::runtime::Icon,
                    label_key: &'static str,
                    target: InputPopupPanel|
     -> AnyView {
        widget({
            let mut btn = Button::new("")
                .accessible_name(ui.now_t(label_key))
                .kind(ButtonKind::Ghost)
                .size(ControlSize::Small);
            Arc::make_mut(&mut btn.style.layout).width = Some(LengthSpec::Fill);
            btn
        })
        .key(key_id)
        .children(
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
            )
            .children((
                widget(IconGlyph::new(icon).size(icon::SM).decorative()),
                widget(
                    Text::new(ui.now_t(label_key))
                        .decorative()
                        .style({
                            let mut st = Type::Label.style();
                            Arc::make_mut(&mut st.layout).min_width = Some(LengthSpec::Px(0.0));
                            st
                        })
                        .truncating(),
                ),
                widget(Stack::spacer()),
                widget(
                    IconGlyph::new(ti::CHEVRON_RIGHT)
                        .size(icon::SM)
                        .role(SemanticColorRole::Muted)
                        .decorative(),
                ),
            )),
        )
        .on_cx(move |_, _: &Activate, cx| {
            target.show(cx);
        })
        .into_any()
    };

    let mut inline_rows = Vec::new();
    let mut typo_rows = Vec::new();
    let mut sheet_rows = Vec::new();
    for &spec in &OVERFLOW_SPECS {
        if layout.shows(spec.tool) {
            continue;
        }
        let row = match spec.action {
            OverflowAction::Toggle { tool, active, .. } => more_tools_toggle_row(
                ui,
                spec.more_key,
                spec.icon,
                spec.label_key,
                move |ui| ui.editor.sel_attrs.with(active),
                move || act(tool()),
            ),
            OverflowAction::ClearFormat => more_tools_toggle_row(
                ui,
                spec.more_key,
                spec.icon,
                spec.label_key,
                |_| false,
                || act(Tool::ClearFormat),
            ),
            OverflowAction::Popup { panel, .. } => {
                jump_row(spec.more_key, spec.icon, spec.label_key, panel)
            }
        };
        match spec.group {
            OverflowGroup::Inline => inline_rows.push(row),
            OverflowGroup::Typo => typo_rows.push(row),
            OverflowGroup::Sheet => sheet_rows.push(row),
        }
    }

    let mut items = Vec::new();
    for group in [inline_rows, typo_rows, sheet_rows] {
        if group.is_empty() {
            continue;
        }
        if !items.is_empty() {
            items.push(kit::rule());
        }
        items.extend(group);
    }

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children(items)
    .into_any();

    super::top_bar::overlay_card_shell("input-popup-more-tools", body)
}

/// How the text looks and inserts: Stickers, Phrases, Effects, Voice split-button,
/// divider, high-frequency formatting (Bold, Color, Clear), plus progressive
/// secondary typography/outline tools and right-aligned cheatsheet (folding
/// overflowed items into `…` as width shrinks).
pub(super) fn toolbar(ui: Ui) -> AnyView {
    let key = move || {
        (
            ui.chrome.locale.get(),
            ui.chrome.chrome_dark.get(),
            ui.chrome.chrome_accent.get(),
            ui.chrome.chrome_contrast.get(),
            ToolbarLayout::for_width(ui.input.toolbar_width.get()),
            ui.display.skin.with(|s| Arc::as_ptr(s) as usize),
            ui.chrome.settings.with(|s| s.hotkeys.input.clone()),
        )
    };
    dynamic(key, move |(_, _, _, _, layout, _, _)| {
        let layout = *layout;
        let divider = crate::ui::kit::vrule;

        let stickers_drop = entity_ref::<Stack>();
        nana_ui::runtime::view::on_mount(move |cx| {
            if let Some(target) = stickers_drop.get() {
                super::workspace::register_sticker_drop(ui, cx, target);
            }
        });
        let stickers_btn = widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
            .entity_ref(stickers_drop)
            .children(popup_tool(
                ui,
                "input-tb-stickers",
                ti::STICKER,
                "dock-stickers",
                InputPopupPanel::Stickers,
                PopoverAlignment::Start,
                Some(super::onboarding::CoachTarget::ToolsAndMore),
            ))
            .into_any();
        let phrases_btn = popup_tool(
            ui,
            "input-tb-phrases",
            ti::QUOTE,
            "tb-phrases",
            InputPopupPanel::Phrases,
            PopoverAlignment::Start,
            Some(super::onboarding::CoachTarget::ToolsAndMore),
        );
        let effects_btn = popup_tool(
            ui,
            "input-tb-effects",
            ti::SPARKLES,
            "wb-effects",
            InputPopupPanel::Effects,
            PopoverAlignment::Start,
            Some(super::onboarding::CoachTarget::ToolsAndMore),
        );
        let voice_label = ui.now_t("wb-voice");
        let voice_btn = widget(tool_button(
            ti::MICROPHONE,
            voice_label.clone(),
            voice_label.clone(),
        ))
        .bind(move |b: &mut IconButton| {
            let (selected, tip) = ui.media.speech.with(|s| {
                let active =
                    s.phase.active() && s.phase != nanatype_speech::controller::Phase::Error;
                let tip =
                    if s.error.is_some() || s.phase == nanatype_speech::controller::Phase::Error {
                        format!("{} · {}", voice_label, s.status(ui))
                    } else {
                        voice_label.clone()
                    };
                (
                    active,
                    Some(nana_ui::runtime::IconButtonTooltip {
                        label: tip.into(),
                        config: Default::default(),
                    }),
                )
            });
            if b.selected != selected {
                b.selected = selected;
            }
            if b.tooltip != tip {
                b.tooltip = tip;
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            use nanatype_speech::controller::Phase;
            let resume = ui.media.speech.with_untracked(|s| {
                matches!(s.phase, Phase::Paused | Phase::Error) || s.error.is_some()
            });
            cx.dispatch_program_all(Msg::Speech(if resume {
                crate::msg::SpeechMsg::Resume
            } else {
                crate::msg::SpeechMsg::Toggle
            }));
        })
        .key("input-tb-voice")
        .into_any();
        let voice_opt_label = ui.now_t("speech-options");
        let mut voice_opt_btn = IconButton::new(ti::CHEVRON_DOWN, voice_opt_label.clone())
            .size(ControlSize::Small)
            .icon_size(icon::SM)
            .with_tooltip(voice_opt_label.clone());
        {
            let l = Arc::make_mut(&mut voice_opt_btn.style.layout);
            l.width = Some(LengthSpec::Px(VOICE_OPTIONS_W));
            l.min_width = Some(LengthSpec::Px(VOICE_OPTIONS_W));
            l.height = Some(LengthSpec::Px(TARGET));
            l.min_height = Some(LengthSpec::Px(TARGET));
            l.padding_left = Some(LengthSpec::Px(0.0));
            l.padding_right = Some(LengthSpec::Px(0.0));
        }
        let voice_opt_tip = voice_opt_btn.tooltip.clone();
        let voice_opt_base = voice_opt_btn.style.clone();
        let voice_options_selected = nana_ui::runtime::view::computed(move || {
            super::popup::is_panel_active(ui, InputPopupPanel::VoiceOptions)
        });
        let voice_options_face = widget(voice_opt_btn)
            .key("input-tb-voice-options")
            .bind(move |b: &mut IconButton| {
                let on = voice_options_selected.get();
                let tip = if on { None } else { voice_opt_tip.clone() };
                if b.tooltip != tip {
                    b.tooltip = tip;
                }
                super::popup::sync_icon_trigger_active(b, on, &voice_opt_base, false);
            })
            .on_cx(move |_, _: &Activate, cx| {
                InputPopupPanel::VoiceOptions.toggle(ui, cx);
            })
            .into_any();
        let voice_options = super::popup::single_popover(
            ui,
            InputPopupPanel::VoiceOptions,
            voice_opt_label,
            PopoverPlacement::Top,
            PopoverAlignment::Start,
            voice_options_face,
        );
        const VOICE_DIVIDER_H: f32 = 14.0;
        let voice_split = widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .surface(SemanticColorRole::Subtle)
                .radius(nana_ui_core::RadiusTier::Md)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((
            voice_btn,
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Px(kit::HAIRLINE))
                    .height(LengthSpec::Px(VOICE_DIVIDER_H))
                    .surface(SemanticColorRole::BorderSoft)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            ),
            voice_options,
        ))
        .into_any();

        let input_keys = ui
            .chrome
            .settings
            .with_untracked(|s| s.hotkeys.input.clone());
        let bound_key = |k: nanatype_settings::InputKey| {
            k.get(&input_keys)
                .map(|h| h.label(super::super::META_LABEL))
        };

        let bold_btn = toggle(
            ui,
            ti::BOLD,
            "tb-bold",
            bound_key(nanatype_settings::InputKey::Bold),
            || Tool::Bold,
            is_bold,
        );
        let color_btn = color_face(ui);
        let size_btn = popup_tool(
            ui,
            "input-tb-size",
            ti::TEXT_SIZE,
            "tb-size",
            InputPopupPanel::Size,
            PopoverAlignment::Center,
            None,
        );

        let authoring_group = widget(
            Stack::row(0.0)
                .gap_step(gap::step::HAIR)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .node_ref(ui.onboarding.anchor_tools)
        .children((stickers_btn, phrases_btn, effects_btn))
        .into_any();

        let mut bar: Vec<AnyView> = vec![authoring_group, voice_split, divider(), bold_btn];
        let push_overflow_tool = |bar: &mut Vec<AnyView>, tool: OverflowTool| {
            let spec = tool.spec();
            let view = match spec.action {
                OverflowAction::Toggle {
                    tool,
                    hotkey,
                    active,
                } => toggle(
                    ui,
                    spec.icon,
                    spec.label_key,
                    hotkey.and_then(bound_key),
                    tool,
                    active,
                ),
                OverflowAction::ClearFormat => widget(tool_button(
                    spec.icon,
                    ui.now_t(spec.label_key),
                    ui.now_t(spec.label_key),
                ))
                .key(spec.tb_key)
                .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(act(Tool::ClearFormat)))
                .into_any(),
                OverflowAction::Popup { panel, alignment } => popup_tool(
                    ui,
                    spec.tb_key,
                    spec.icon,
                    spec.label_key,
                    panel,
                    alignment,
                    None,
                ),
            };
            bar.push(view);
        };
        for tool in [
            OverflowTool::Italic,
            OverflowTool::Underline,
            OverflowTool::Strike,
        ] {
            if layout.shows(tool) {
                push_overflow_tool(&mut bar, tool);
            }
        }
        if layout.shows(OverflowTool::Italic) {
            bar.push(divider());
        }
        bar.push(color_btn);
        bar.push(size_btn);
        for tool in [OverflowTool::Font, OverflowTool::Align] {
            if layout.shows(tool) {
                push_overflow_tool(&mut bar, tool);
            }
        }
        if layout.shows(OverflowTool::Stroke) {
            bar.push(divider());
            push_overflow_tool(&mut bar, OverflowTool::Stroke);
        }
        for tool in [OverflowTool::Ruby, OverflowTool::ClearFormat] {
            if layout.shows(tool) {
                push_overflow_tool(&mut bar, tool);
            }
        }
        bar.push(widget(Stack::spacer()).into_any());

        if layout.has_overflow() {
            let more_label = ui.now_t("tb-more");
            let more_btn_raw = tool_button(ti::DOTS, more_label.clone(), more_label.clone());
            let more_tip = more_btn_raw.tooltip.clone();
            let more_base = more_btn_raw.style.clone();
            let is_more_group = move |p: InputPopupPanel| {
                p == InputPopupPanel::MoreTools || layout.overflows_panel(p)
            };
            let more_selected = nana_ui::runtime::view::computed(move || {
                !ui.input.close_prompt_open.get()
                    && is_more_group(crate::ui::effective_input_popup(ui))
            });
            let more_face = widget(more_btn_raw)
                .key("input-tb-more")
                .bind(move |b: &mut IconButton| {
                    let on = more_selected.get();
                    let tip = if on { None } else { more_tip.clone() };
                    if b.tooltip != tip {
                        b.tooltip = tip;
                    }
                    super::popup::sync_icon_trigger_active(b, on, &more_base, false);
                })
                .on_cx(move |_, _: &Activate, cx| {
                    if is_more_group(ui.input.popup.get_untracked()) {
                        InputPopupPanel::None.show(cx);
                    } else {
                        InputPopupPanel::MoreTools.show(cx);
                    }
                })
                .into_any();
            let more_popover = super::popup::anchored_popover(
                ui,
                InputPopupPanel::MoreTools,
                more_label,
                PopoverPlacement::Top,
                PopoverAlignment::End,
                more_face,
                move |p| {
                    is_more_group(p).then_some(if layout.overflows_panel(p) {
                        p
                    } else {
                        InputPopupPanel::MoreTools
                    })
                },
            );
            bar.push(more_popover);
        } else {
            push_overflow_tool(&mut bar, OverflowTool::CheatSheet);
        }
        widget(
            Stack::bar(0.0)
                .gap_step(gap::step::HAIR)
                .height(LengthSpec::Px(TOOLBAR_H))
                .padding_step(inset::step::BAR_X, inset::step::CHIP_Y)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .key("input-toolbar")
        .on_cx(move |_, e: &SizeChanged, cx| {
            if !e.width.is_finite() || e.width <= 0.0 {
                return;
            }
            if (ui.input.toolbar_width.get_untracked() - e.width).abs() > 0.5 {
                ui.input.toolbar_width.set(e.width);
            }
            if !ToolbarLayout::for_width(e.width).has_overflow()
                && ui.input.popup.get_untracked() == InputPopupPanel::MoreTools
            {
                InputPopupPanel::None.show(cx);
            }
        })
        .children(bar)
        .into_any()
    })
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::{AgentSession, RuntimeAgentSession};
    use nanatype_settings::Settings;

    fn overflow_tool_label_key(tool: OverflowTool) -> &'static str {
        tool.spec().label_key
    }

    #[test]
    fn toolbar_layout_progresses_monotonically_without_single_item_overflow() {
        let mut prev_shown = 0;
        let mut steps = Vec::new();
        for w in 280..=700 {
            let layout = ToolbarLayout::for_width(w as f32);
            assert!(
                layout.shown() >= prev_shown,
                "non-monotonic layout at width {w}: {} < {prev_shown}",
                layout.shown()
            );
            prev_shown = layout.shown();
            assert_ne!(
                layout.overflow_tools().len(),
                1,
                "single-item MoreTools overflow at width {w}"
            );
            if steps.last().copied() != Some(layout.shown()) {
                steps.push(layout.shown());
            }
        }
        assert_eq!(steps, vec![0, 1, 2, 3, 4, 5, 6, 7, 9]);
        assert_eq!(
            ToolbarLayout::for_width(ToolbarLayout::required_width(1) + FIT_MARGIN).shown(),
            1
        );
        assert_eq!(
            ToolbarLayout::for_width(ToolbarLayout::required_width(3) + FIT_MARGIN).shown(),
            3
        );
        let full = ToolbarLayout::for_width(ToolbarLayout::required_width(9) + FIT_MARGIN);
        assert!(!full.has_overflow());
        assert_eq!(full, ToolbarLayout::for_width(700.0));
    }

    #[test]
    fn toolbar_controls_share_the_compact_height_and_vertical_center() {
        let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        for locale in [Locale::ZhCn, Locale::EnUs, Locale::JaJp] {
            for width in [
                300, 340, 360, 380, 410, 440, 470, 500, 530, 560, 640, 720, 920,
            ] {
                for mode in [InputMode::Compose, InputMode::Mirror] {
                    for scale in [1.0, 1.5, 2.0] {
                        let mut settings = Settings::default();
                        settings.general.input_mode = mode;
                        let ui = Ui::new(Arc::new(settings), skin.clone(), locale);
                        let id = DocumentId::new(1).unwrap();
                        let mut document = RuntimeDocument::new(id);
                        document
                            .context_mut()
                            .set_theme_tokens(crate::ui::kit::theme::compile(false))
                            .unwrap();
                        document
                            .context_mut()
                            .mount_view_root(id, move || toolbar(ui))
                            .unwrap();
                        let mut session = RuntimeAgentSession::new_scaled(
                            document,
                            width,
                            TOOLBAR_H as u32,
                            scale,
                        )
                        .unwrap();
                        session.flush().unwrap();
                        let nodes = session.accessibility_dump();
                        let layout = ToolbarLayout::for_width(width as f32);
                        let mut expected = vec![
                            "dock-stickers",
                            "tb-phrases",
                            "wb-effects",
                            "wb-voice",
                            "speech-options",
                            "tb-bold",
                            "tb-color",
                            "tb-size",
                        ];
                        let mut hidden = Vec::new();
                        for tool in OverflowTool::ALL {
                            let key = overflow_tool_label_key(tool);
                            if layout.shows(tool) {
                                expected.push(key);
                            } else {
                                hidden.push(key);
                            }
                        }
                        if layout.has_overflow() {
                            expected.push("tb-more");
                        } else {
                            hidden.push("tb-more");
                        }
                        for key in &hidden {
                            let label = ui.now_t(key);
                            assert!(
                                !nodes
                                    .iter()
                                    .any(|node| node.label.as_deref() == Some(label.as_str())),
                                "unexpected overflowed toolbar control {key} at width={width}"
                            );
                        }
                        let controls = expected.iter().map(|key| {
                            let label = ui.now_t(key);
                            nodes
                                .iter()
                                .find(|node| node.label.as_deref() == Some(label.as_str()))
                                .unwrap_or_else(|| {
                                    panic!("missing toolbar control {label} at width={width}")
                                })
                        });
                        for node in controls {
                            let bounds = &node.bounds;
                            assert!(
                                (bounds.height - TARGET).abs() <= 1.0 / scale,
                                "{locale:?}, width={width}, {mode:?}, {scale}x: {node:?}"
                            );
                            assert!(
                                (bounds.y + bounds.height / 2.0 - TOOLBAR_H / 2.0).abs()
                                    <= 1.0 / scale,
                                "{locale:?}, width={width}, {mode:?}, {scale}x: {node:?}"
                            );
                            assert!(
                                bounds.width > 0.0
                                    && bounds.x >= 0.0
                                    && bounds.x + bounds.width <= width as f32 + 1.0 / scale,
                                "toolbar control clipped: {locale:?}, width={width}: {node:?}"
                            );
                        }
                        if locale == Locale::ZhCn && mode == InputMode::Compose {
                            // Symmetric glyphs on menu triggers: their ink is
                            // centred in the trigger, as an icon button's is.
                            let (size, rgba) = session.screenshot_rgba().unwrap();
                            let px = |x: u32, y: u32| {
                                let i = ((y * size.width + x) * 4) as usize;
                                rgba[i..i + 3].iter().map(|&c| u32::from(c)).sum::<u32>() / 3
                            };
                            for key in ["tb-more", "tb-color", "tb-cheatsheet"]
                                .into_iter()
                                .filter(|k| expected.contains(k))
                            {
                                let label = ui.now_t(key);
                                let Some(node) = nodes
                                    .iter()
                                    .find(|node| node.label.as_deref() == Some(label.as_str()))
                                else {
                                    continue;
                                };
                                let b = &node.bounds;
                                let to_px = |v: f32| (v * scale).round() as u32;
                                let (x0, x1) = (to_px(b.x), to_px(b.x + b.width).min(size.width));
                                let (y0, y1) = (to_px(b.y), to_px(b.y + b.height).min(size.height));
                                let bg = px(x0, y0);
                                let ink: Vec<u32> = (x0..x1)
                                    .filter(|&x| (y0..y1).any(|y| px(x, y).abs_diff(bg) > 40))
                                    .collect();
                                let (first, last) = (ink[0], ink[ink.len() - 1] + 1);
                                let ink_center = (first + last) as f32 / 2.0 / scale;
                                assert!(
                                    (ink_center - (b.x + b.width / 2.0)).abs() <= 1.0,
                                    "{key} glyph off-centre: width={width}, {scale}x: \
                                     ink centre {ink_center}, {node:?}"
                                );
                            }
                        }
                        if locale == Locale::ZhCn
                            && mode == InputMode::Compose
                            && let Some(out) = std::env::var_os("NANATYPE_TOOLBAR_CAPTURE_DIR")
                        {
                            let out = std::path::PathBuf::from(out);
                            std::fs::create_dir_all(&out).unwrap();
                            session
                                .screenshot_png(out.join(format!("toolbar-{width}-{scale}x.png")))
                                .unwrap();
                        }
                    }
                }
            }
        }
    }

    fn settle(session: &mut RuntimeAgentSession) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static CLOCK: AtomicU64 = AtomicU64::new(1);
        let now = std::time::Duration::from_secs(CLOCK.fetch_add(1, Ordering::Relaxed));
        session.document_mut().context_mut().advance_animations(now);
        session.document_mut().sync_presentation_clock(now);
        session.flush().unwrap();
    }

    fn find_keyed(
        session: &RuntimeAgentSession,
        key: &str,
    ) -> Option<nana_ui_devtools::agent::AccessibilityDumpNode> {
        session.accessibility_dump().into_iter().find(|n| {
            n.agent_path
                .as_deref()
                .is_some_and(|p| p.rsplit('/').next() == Some(key))
        })
    }

    fn has_key(session: &RuntimeAgentSession, key: &str) -> bool {
        find_keyed(session, key).is_some()
    }

    fn pump_popup(ui: Ui, session: &mut RuntimeAgentSession) {
        for message in session.document_mut().context_mut().take_program_messages() {
            if let Ok(message) = message.downcast::<crate::msg::Msg>()
                && let crate::msg::Msg::Window(crate::msg::WindowMsg::SetInputPopup(panel)) =
                    *message
            {
                ui.input.popup.set_if_changed(panel);
            }
        }
    }

    fn click_key(ui: Ui, session: &mut RuntimeAgentSession, key: &str) {
        let b = find_keyed(session, key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .bounds;
        session
            .click_xy(b.x + b.width / 2.0, b.y + b.height / 2.0)
            .unwrap();
        settle(session);
        pump_popup(ui, session);
        settle(session);
    }

    #[test]
    fn more_tools_card_tracks_only_overflowed_tools_and_closes_when_widened() {
        let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        let mut settings = Settings::default();
        settings.general.onboarding_done = true;
        let ui = Ui::new(Arc::new(settings), skin, Locale::ZhCn);
        let id = DocumentId::new(1).unwrap();
        let mut document = RuntimeDocument::new(id);
        document
            .context_mut()
            .set_theme_tokens(crate::ui::kit::theme::compile(false))
            .unwrap();
        document
            .context_mut()
            .mount_view_root(id, move || super::super::input_window(ui))
            .unwrap();
        let mut session = RuntimeAgentSession::new(document, 360, 380).unwrap();
        settle(&mut session);

        // 440x520: Italic/Underline/Strike are on the toolbar; Font..CheatSheet are in MoreTools.
        session.set_viewport(440, 520, 1.0).unwrap();
        settle(&mut session);
        settle(&mut session);
        assert!(has_key(&session, "input-tb-size"));
        click_key(ui, &mut session, "input-tb-more");
        assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::MoreTools);
        for omitted in [
            "input-more-italic",
            "input-more-underline",
            "input-more-strike",
        ] {
            assert!(!has_key(&session, omitted), "unexpected {omitted} at 440");
        }
        for shown in [
            "input-more-font",
            "input-more-align",
            "input-more-stroke",
            "input-more-ruby",
            "input-more-clear-format",
            "input-more-cheatsheet",
        ] {
            assert!(has_key(&session, shown), "missing {shown} at 440");
        }

        // 500x520: Font and Align move onto the toolbar and out of MoreTools.
        session.set_viewport(500, 520, 1.0).unwrap();
        settle(&mut session);
        settle(&mut session);
        assert!(has_key(&session, "input-tb-font"));
        assert!(has_key(&session, "input-tb-align"));
        assert!(!has_key(&session, "input-more-font"));
        assert!(!has_key(&session, "input-more-align"));
        for shown in [
            "input-more-stroke",
            "input-more-ruby",
            "input-more-clear-format",
            "input-more-cheatsheet",
        ] {
            assert!(has_key(&session, shown), "missing {shown} at 500");
        }

        // Jumping from MoreTools to an overflowed panel stays anchored inside 500x520.
        click_key(ui, &mut session, "input-more-stroke");
        assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::Stroke);
        let stroke_b = find_keyed(&session, "input-popup-stroke")
            .expect("missing input-popup-stroke")
            .bounds;
        assert!(
            stroke_b.x >= -0.5
                && stroke_b.x + stroke_b.width <= 500.5
                && stroke_b.y >= -0.5
                && stroke_b.y + stroke_b.height <= 520.5,
            "stroke popover out of bounds: {stroke_b:?}"
        );

        // Close Stroke via the overflow trigger, reopen MoreTools at 500x520, then widen to 600x520:
        // MoreTools closes and CheatSheet appears.
        click_key(ui, &mut session, "input-tb-more");
        assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);
        click_key(ui, &mut session, "input-tb-more");
        assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::MoreTools);
        session.set_viewport(600, 520, 1.0).unwrap();
        settle(&mut session);
        pump_popup(ui, &mut session);
        settle(&mut session);
        assert!(!has_key(&session, "input-tb-more"));
        assert!(has_key(&session, "input-tb-cheatsheet"));
        assert_eq!(ui.input.popup.get_untracked(), InputPopupPanel::None);
    }
}
