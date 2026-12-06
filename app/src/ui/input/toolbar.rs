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
const VOICE_OPTIONS_W: f32 = 18.0;
/// Input windows narrower than this fold typography and outline tools into "…".
const COMPACT_BELOW: f32 = 610.0;

/// A toolbar icon button: the shared glyph size in a 28px square, in the
/// toolbar ink, with its tooltip.
pub(super) fn tool_button(
    icon: nana_ui::runtime::Icon,
    label: String,
    tip: String,
) -> IconButton {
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
    keys: Option<&'static str>,
    tool_of: fn() -> Tool,
    pressed: fn(&RichSelectionAttrs) -> bool,
) -> AnyView {
    widget(tool_button(
        icon,
        ui.now_t(label),
        with_shortcut(ui.now_t(label), keys),
    ))
    .bind(move |b: &mut IconButton| {
        let on = !ui.source_mode.get() && ui.sel_attrs.with(pressed);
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

/// A toolbar button shown pressed while `on` holds, sending `msg()`.
pub(in crate::ui) fn pressed_tool(
    icon: nana_ui::runtime::Icon,
    label: String,
    on: impl Fn() -> bool + Send + 'static,
    msg: impl Fn() -> Msg + Send + 'static,
) -> nana_ui::runtime::view::El<IconButton> {
    widget(tool_button(icon, label.clone(), label))
        .bind(move |b: &mut IconButton| {
            let on = on();
            if b.selected != on {
                b.selected = on;
            }
        })
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(msg()))
}

/// Swaps the editor for the draft's markup source.
fn source_toggle(ui: Ui) -> AnyView {
    pressed_tool(
        ti::CODE,
        ui.now_t("tb-source"),
        move || ui.source_mode.get(),
        || Msg::Editor(EditorMsg::ToggleSource),
    )
    .key("input-tb-source")
    .into_any()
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
fn opens(
    button: IconButton,
    open: Signal<bool>,
) -> nana_ui::runtime::view::El<IconButton> {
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

/// Draw an icon button as the onboarding guide's current target (unless it
/// is already shown pressed), or give it its own style back.
pub(super) fn apply_coach_highlight(b: &mut IconButton, base: &NodeStyle, highlighted: bool) {
    let next = if highlighted && !b.selected {
        let mut st = base.clone();
        kit::FramePaint::CHOSEN.apply(&mut st);
        st
    } else {
        base.clone()
    };
    if b.style != next {
        b.style = next;
    }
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
    let face = widget(btn)
        .key(key)
        .bind(move |b: &mut IconButton| {
            let on = crate::ui::effective_input_popup(ui) == target;
            if b.selected != on {
                b.selected = on;
            }
            let tip = if on { None } else { tooltip.clone() };
            if b.tooltip != tip {
                b.tooltip = tip;
            }
            let hl = coach.is_some_and(|c| super::onboarding::is_target(ui, c));
            apply_coach_highlight(b, &base_style, hl);
        })
        .on_cx(move |_, _: &Activate, cx| {
            target.toggle(ui, cx);
        })
        .into_any();
    super::popup::single_popover(
        ui,
        target,
        label,
        PopoverPlacement::Top,
        alignment,
        face,
    )
}

/// Floating overflow card (`InputPopupPanel::MoreTools`) shown when `< COMPACT_BELOW`.
pub(super) fn more_tools_card(ui: Ui) -> AnyView {
    let toggle_row = |key_id: &'static str,
                      icon: nana_ui::runtime::Icon,
                      label_key: &'static str,
                      active: fn(Ui) -> bool,
                      msg: fn() -> Msg|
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
                    IconGlyph::new(ti::CHECK)
                        .size(icon::SM)
                        .role(SemanticColorRole::AccentOnSoft)
                        .decorative(),
                )
                .visible(move || active(ui)),
            )),
        )
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(msg());
        })
        .into_any()
    };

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
            target.show(ui, cx);
        })
        .into_any()
    };

    let body = widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .width(LengthSpec::Fill),
    )
    .children((
        toggle_row(
            "input-more-italic",
            ti::ITALIC,
            "tb-italic",
            |ui| !ui.source_mode.get() && ui.sel_attrs.with(is_italic),
            || act(Tool::Italic),
        ),
        toggle_row(
            "input-more-underline",
            ti::UNDERLINE,
            "tb-underline",
            |ui| !ui.source_mode.get() && ui.sel_attrs.with(is_underline),
            || act(Tool::Underline),
        ),
        toggle_row(
            "input-more-strike",
            ti::STRIKETHROUGH,
            "tb-strike",
            |ui| !ui.source_mode.get() && ui.sel_attrs.with(is_strike),
            || act(Tool::Strike),
        ),
        kit::rule(),
        jump_row("input-more-size", ti::TEXT_SIZE, "tb-size", InputPopupPanel::Size),
        jump_row("input-more-font", ti::TYPOGRAPHY, "tb-font", InputPopupPanel::Font),
        jump_row("input-more-align", ti::ALIGN_CENTER, "tb-align", InputPopupPanel::Align),
        jump_row("input-more-stroke", ti::BORDER_OUTER, "tb-stroke", InputPopupPanel::Stroke),
        jump_row("input-more-ruby", ti::LANGUAGE_HIRAGANA, "tb-ruby", InputPopupPanel::Ruby),
        kit::rule(),
        toggle_row(
            "input-more-source",
            ti::CODE,
            "tb-source",
            |ui| ui.source_mode.get(),
            || Msg::Editor(EditorMsg::ToggleSource),
        ),
        jump_row("input-more-cheatsheet", ti::HELP, "tb-cheatsheet", InputPopupPanel::CheatSheet),
    ))
    .into_any();

    super::top_bar::overlay_card_shell(
        ui,
        "input-popup-more-tools",
        ui.now_t("wb-more-tools-title"),
        body,
    )
}

/// How the text looks and inserts: Stickers, Phrases, Effects, Voice split-button,
/// divider, high-frequency formatting (Bold, Color, Clear), secondary typography/outline,
/// and right-aligned source/cheatsheet (or overflow `…` when compact).
pub(super) fn toolbar(ui: Ui) -> AnyView {
    let available_width = signal(crate::windows::INPUT_SIZE.0);
    let key = move || {
        (
            ui.locale.get(),
            ui.chrome_dark.get(),
            ui.chrome_accent.get(),
            ui.chrome_contrast.get(),
            available_width.get() < COMPACT_BELOW,
            ui.skin.with(|s| Arc::as_ptr(s) as usize),
            ui.settings.with(|s| s.hotkeys.input.clone()),
        )
    };
    dynamic(key, move |(_, _, _, _, compact, _, _)| {
        let compact = *compact;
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
        let voice_btn = pressed_tool(
            ti::MICROPHONE,
            ui.now_t("wb-voice"),
            move || ui.speech.with(|s| s.phase.active()),
            || Msg::Speech(crate::msg::SpeechMsg::Toggle),
        )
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
        let voice_options_face = widget(voice_opt_btn)
            .key("input-tb-voice-options")
            .bind(move |b: &mut IconButton| {
                let on = crate::ui::effective_input_popup(ui) == InputPopupPanel::VoiceOptions;
                if b.selected != on {
                    b.selected = on;
                }
                let tip = if on { None } else { voice_opt_tip.clone() };
                if b.tooltip != tip {
                    b.tooltip = tip;
                }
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
        let voice_split = widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .children((voice_btn, voice_options))
        .into_any();

        let clear_btn = widget(tool_button(
            ti::CLEAR_FORMATTING,
            ui.now_t("tb-clear-format"),
            ui.now_t("tb-clear-format"),
        ))
        .key("input-tb-clear-format")
        .on_cx(|_, _: &Activate, cx| cx.dispatch_program_all(act(Tool::ClearFormat)))
        .into_any();

        let bold_btn = toggle(
            ui,
            ti::BOLD,
            "tb-bold",
            Some("Ctrl+B"),
            || Tool::Bold,
            is_bold,
        );
        let color_btn = color_face(ui);

        let mut bar: Vec<AnyView> = vec![
            stickers_btn,
            phrases_btn,
            effects_btn,
            voice_split,
            divider(),
            bold_btn,
        ];
        if compact {
            let more_label = ui.now_t("tb-more");
            let more_btn_raw = tool_button(ti::DOTS, more_label.clone(), more_label.clone());
            let more_tip = more_btn_raw.tooltip.clone();
            let is_more_group = |p: InputPopupPanel| {
                matches!(
                    p,
                    InputPopupPanel::MoreTools
                        | InputPopupPanel::Size
                        | InputPopupPanel::Font
                        | InputPopupPanel::Align
                        | InputPopupPanel::Stroke
                        | InputPopupPanel::Ruby
                        | InputPopupPanel::CheatSheet
                )
            };
            let more_face = widget(more_btn_raw)
                .key("input-tb-more")
                .bind(move |b: &mut IconButton| {
                    let on = is_more_group(crate::ui::effective_input_popup(ui));
                    if b.selected != on {
                        b.selected = on;
                    }
                    let tip = if on { None } else { more_tip.clone() };
                    if b.tooltip != tip {
                        b.tooltip = tip;
                    }
                })
                .on_cx(move |_, _: &Activate, cx| {
                    if is_more_group(ui.input_popup.get_untracked()) {
                        InputPopupPanel::None.show(ui, cx);
                    } else {
                        InputPopupPanel::MoreTools.show(ui, cx);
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
                is_more_group,
                |p| {
                    if matches!(
                        p,
                        InputPopupPanel::Size
                            | InputPopupPanel::Font
                            | InputPopupPanel::Align
                            | InputPopupPanel::Stroke
                            | InputPopupPanel::Ruby
                            | InputPopupPanel::CheatSheet
                    ) {
                        p
                    } else {
                        InputPopupPanel::MoreTools
                    }
                },
            );
            bar.extend([
                color_btn,
                clear_btn,
                widget(Stack::spacer()).into_any(),
                more_popover,
            ]);
        } else {
            bar.extend([
                toggle(
                    ui,
                    ti::ITALIC,
                    "tb-italic",
                    Some("Ctrl+I"),
                    || Tool::Italic,
                    is_italic,
                ),
                toggle(
                    ui,
                    ti::UNDERLINE,
                    "tb-underline",
                    Some("Ctrl+U"),
                    || Tool::Underline,
                    is_underline,
                ),
                toggle(
                    ui,
                    ti::STRIKETHROUGH,
                    "tb-strike",
                    None,
                    || Tool::Strike,
                    is_strike,
                ),
                divider(),
                color_btn,
                popup_tool(
                    ui,
                    "input-tb-size",
                    ti::TEXT_SIZE,
                    "tb-size",
                    InputPopupPanel::Size,
                    PopoverAlignment::Center,
                    None,
                ),
                popup_tool(
                    ui,
                    "input-tb-font",
                    ti::TYPOGRAPHY,
                    "tb-font",
                    InputPopupPanel::Font,
                    PopoverAlignment::Center,
                    None,
                ),
                popup_tool(
                    ui,
                    "input-tb-align",
                    ti::ALIGN_CENTER,
                    "tb-align",
                    InputPopupPanel::Align,
                    PopoverAlignment::Center,
                    None,
                ),
                divider(),
                popup_tool(
                    ui,
                    "input-tb-stroke",
                    ti::BORDER_OUTER,
                    "tb-stroke",
                    InputPopupPanel::Stroke,
                    PopoverAlignment::Center,
                    None,
                ),
                popup_tool(
                    ui,
                    "input-tb-ruby",
                    ti::LANGUAGE_HIRAGANA,
                    "tb-ruby",
                    InputPopupPanel::Ruby,
                    PopoverAlignment::Center,
                    None,
                ),
                clear_btn,
                widget(Stack::spacer()).into_any(),
                source_toggle(ui),
                popup_tool(
                    ui,
                    "input-tb-cheatsheet",
                    ti::HELP,
                    "tb-cheatsheet",
                    InputPopupPanel::CheatSheet,
                    PopoverAlignment::End,
                    None,
                ),
            ]);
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
        .on(move |e: &SizeChanged| {
            if available_width.get_untracked() != e.width {
                available_width.set(e.width);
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
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;
    use nanatype_i18n::Locale;

    #[test]
    fn toolbar_controls_share_the_compact_height_and_vertical_center() {
        let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        for locale in [Locale::ZhCn, Locale::EnUs, Locale::JaJp] {
            for width in [360, 440, 560, 640, 720, 920] {
                for mode in [InputMode::Compose, InputMode::Mirror] {
                    for scale in [1.0, 1.5, 2.0] {
                        let mut settings = Settings::default();
                        settings.general.input_mode = mode;
                        settings.skin.overrides.region = Some([width as f32, 200.0]);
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
                        let nodes = session.accessibility_dump();
                        let expected: &[&str] = if (width as f32) < COMPACT_BELOW {
                            &[
                                "dock-stickers",
                                "tb-phrases",
                                "wb-effects",
                                "wb-voice",
                                "speech-options",
                                "tb-bold",
                                "tb-color",
                                "tb-clear-format",
                                "tb-more",
                            ]
                        } else {
                            &[
                                "dock-stickers",
                                "tb-phrases",
                                "wb-effects",
                                "wb-voice",
                                "speech-options",
                                "tb-bold",
                                "tb-italic",
                                "tb-underline",
                                "tb-strike",
                                "tb-color",
                                "tb-size",
                                "tb-font",
                                "tb-align",
                                "tb-stroke",
                                "tb-ruby",
                                "tb-clear-format",
                                "tb-source",
                                "tb-cheatsheet",
                            ]
                        };
                        let controls = expected.iter().map(|key| {
                            let label = ui.now_t(key);
                            nodes
                                .iter()
                                .find(|node| node.label.as_deref() == Some(label.as_str()))
                                .unwrap_or_else(|| panic!("missing toolbar control {label}"))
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
}
