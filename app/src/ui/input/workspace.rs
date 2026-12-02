//! Bottom status-capsule & action bar, plus shared phrase list and sticker drop handler.

use super::toolbar::{Tip, menu};
use super::*;
use crate::msg::{ChatMsg, EditorMsg, StickerMsg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{gap, inset};
use nanatype_settings::InputDockLayout;

/// Width below which the bottom status capsules fold labels into tooltips.
const COMPACT_FOOTER_BELOW: f32 = 560.0;
/// Horizontal padding inside a desktop status capsule.
const CAPSULE_PAD_X: f32 = 6.0;
/// Maximum width of the skin name inside the Appearance status capsule.
const SKIN_LABEL_MAX_W: f32 = 84.0;

pub(super) fn desired_extra_height(ui: Ui) -> f32 {
    let mut extra = 0.0;
    if ui.input_chat_open.get_untracked() {
        extra += crate::windows::CHAT_PANE_H;
    }
    if !ui.settings.with_untracked(|s| s.general.onboarding_done) {
        extra += crate::windows::ONBOARDING_BAR_H;
    }
    extra
}

/// Keep persisting control-group fold state inside `input_dock`.
pub(super) fn dock_to(ui: Ui, layout: InputDockLayout) -> Msg {
    let layout = layout.normalized();
    if ui.input_dock.get_untracked() != layout {
        ui.input_dock.set(layout);
    }
    Msg::Chat(ChatMsg::Dock(layout))
}

/// Folder drops on the stickers toolbar button open the Stickers popup and import packs.
pub(super) fn register_sticker_drop(
    ui: Ui,
    cx: &mut nana_ui::runtime::AppContext,
    target: nana_ui::runtime::Entity<Stack>,
) {
    let _ = cx.set_drop_target(target, nana_ui_core::DropAccepts::files());
    let _ = cx.on(
        target,
        move |_, event: &nana_ui::runtime::FileDropEvent, cx| match event {
            nana_ui::runtime::FileDropEvent::Hovered { .. } => {
                if ui.input_popup.get_untracked() != InputPopupPanel::Stickers {
                    ui.input_popup.set(InputPopupPanel::Stickers);
                    cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(
                        InputPopupPanel::Stickers,
                    )));
                }
            }
            nana_ui::runtime::FileDropEvent::Dropped { paths, .. } => {
                ui.input_popup.set(InputPopupPanel::Stickers);
                cx.dispatch_program_all(Msg::Window(WindowMsg::SetInputPopup(
                    InputPopupPanel::Stickers,
                )));
                cx.dispatch_program_all(Msg::Sticker(StickerMsg::ImportFolders(
                    paths.to_vec(),
                )));
            }
            nana_ui::runtime::FileDropEvent::Left => {}
        },
    );
}

/// A phrase as a card: its name, and the start of what it puts in.
fn phrase_card(index: usize, phrase: &nanatype_settings::QuickPhrase) -> AnyView {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.width = Some(LengthSpec::Fill);
        l.border_width = Some(kit::HAIRLINE);
        l.border_style = Some(nana_ui_core::BorderStyle::Solid);
        l.padding_left = Some(LengthSpec::Px(inset::CARD));
        l.padding_right = Some(LengthSpec::Px(inset::CARD));
        l.padding_top = Some(LengthSpec::Px(gap::TIGHT));
        l.padding_bottom = Some(LengthSpec::Px(gap::TIGHT));
    }
    st.radius = Some(nana_ui_core::RadiusTier::Md);
    st.border = Some(SemanticColorRole::BorderSoft);
    st.background = Some(SemanticColorRole::Surface);
    st.foreground = Some(SemanticColorRole::Text);
    st.interaction.hovered.border = Some(SemanticColorRole::Accent);
    st.interaction.hovered.background = Some(SemanticColorRole::Selected);
    let preview = phrase.markup.replace(['\r', '\n'], " ");
    widget(
        Button::new("")
            .accessible_name(phrase.label.clone())
            .kind(ButtonKind::Ghost)
            .style(st),
    )
    .key(format!("input-dock-phrase-{index}"))
    .children(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::HAIR)
                .width(LengthSpec::Fill)
                .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
        )
        .children((
            widget(
                Text::new(phrase.label.clone())
                    .decorative()
                    .style(crate::ui::kit::Type::Strong.style())
                    .truncating(),
            ),
            widget(
                Text::new(preview)
                    .decorative()
                    .style(crate::ui::kit::Type::Micro.style())
                    .color(SemanticColorRole::Muted)
                    .truncating(),
            ),
        )),
    )
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Editor(EditorMsg::InsertPhrase(index)))
    })
    .into_any()
}

/// Saved phrases, and the way to Settings to add or edit them.
pub(super) fn phrases(ui: Ui) -> AnyView {
    let manage = move || {
        widget(
            Button::new(ui.now_t("dock-phrases-manage"))
                .kind(ButtonKind::Subtle)
                .size(ControlSize::Small),
        )
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: super::super::settings::Page::AssetsVoice,
                subtab: 0,
                advanced: false,
            }))
        })
    };
    let list = dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| s.assets.phrases.clone()),
            )
        },
        move |(_, phrases)| {
            if phrases.is_empty() {
                return crate::ui::empty_state::card_with_action_view(
                    ui,
                    ti::QUOTE,
                    "empty-phrases",
                    "wb-phrases-empty-hint",
                    manage().into_any(),
                );
            }
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill),
            )
            .children(
                phrases
                    .iter()
                    .enumerate()
                    .map(|(i, p)| phrase_card(i, p))
                    .collect::<Vec<_>>(),
            )
            .into_any()
        },
    );
    widget(
        Stack::fill_column(0.0)
            .gap_step(gap::step::CONTROL)
            .with_layout(|l| {
                l.min_height = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
            }),
    )
    .children((
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .width(LengthSpec::Fill),
        )
        .children((
            caption(ui.now_t("tb-phrases")),
            widget(Stack::spacer()),
            manage(),
        )),
        widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
            l.width = Some(LengthSpec::Fill);
            l.height = Some(LengthSpec::Px(0.0));
            l.min_height = Some(LengthSpec::Px(0.0));
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
        }))
        .key("input-dock-phrases-scroll")
        .children(list),
    ))
    .into_any()
}

/// Who the next line is said by, when there is more than one character.
fn character_picker(ui: Ui) -> AnyView {
    let open = signal(false);
    let picker = dynamic(
        move || {
            ui.settings.with(|s| {
                let g = &s.general;
                let names: Vec<String> = g
                    .characters
                    .iter()
                    .enumerate()
                    .map(|(i, c)| crate::ui::character_name(ui, i, c))
                    .collect();
                (names, g.character)
            })
        },
        move |(names, active)| {
            if names.len() < 2 {
                return None::<AnyView>.into_any();
            }
            let items = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    widget(ActionMenuItem::new(name.clone()).radio(i == *active))
                        .on_cx(move |_, _: &Activate, cx| {
                            open.set(false);
                            cx.dispatch_program_all(Msg::Hotkey(
                                crate::msg::GlobalAction::Character(i),
                            ));
                        })
                        .into_any()
                })
                .collect();
            let label = ui.tr(
                "input-character",
                &[("name", names[*active].clone().into())],
            );
            menu(ti::USER, label, Tip::Above, open, items)
        },
    );
    // Takes no room in the bar while there is only one character.
    widget(Stack::row(0.0).with_layout(|l| {
        l.width = Some(LengthSpec::Shrink);
        l.flex_grow = Some(0.0);
        l.flex_shrink = Some(0.0);
    }))
    .key("input-character-picker")
    .visible(move || ui.settings.with(|s| s.general.characters.len() > 1))
    .children(picker)
    .into_any()
}

fn status_capsule_style(active: bool, highlighted: bool, compact: bool) -> NodeStyle {
    let mut st = NodeStyle::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.border_width = Some(kit::HAIRLINE);
        l.border_style = Some(nana_ui_core::BorderStyle::Solid);
        let pad_x = if compact { inset::CHIP_Y } else { CAPSULE_PAD_X };
        l.padding_left = Some(LengthSpec::Px(pad_x));
        l.padding_right = Some(LengthSpec::Px(pad_x));
        l.padding_top = Some(LengthSpec::Px(gap::HAIR));
        l.padding_bottom = Some(LengthSpec::Px(gap::HAIR));
        l.flex_shrink = Some(0.0);
    }
    st.radius = Some(nana_ui_core::RadiusTier::Full);
    if active {
        st.background = Some(SemanticColorRole::AccentSoft);
        st.border = Some(SemanticColorRole::Accent);
        st.foreground = Some(SemanticColorRole::AccentOnSoft);
        st.interaction.hovered.background = Some(SemanticColorRole::AccentSoft);
        st.interaction.hovered.border = Some(SemanticColorRole::Accent);
    } else if highlighted {
        st.background = Some(SemanticColorRole::AccentSoft);
        st.border = Some(SemanticColorRole::Accent);
        st.foreground = Some(SemanticColorRole::AccentOnSoft);
        st.interaction.hovered.background = Some(SemanticColorRole::AccentSoft);
        st.interaction.hovered.border = Some(SemanticColorRole::Accent);
        st = st.ring(SemanticColorRole::Accent, super::onboarding::COACH_RING);
    } else {
        st.background = Some(SemanticColorRole::Subtle);
        st.border = Some(SemanticColorRole::BorderSoft);
        st.foreground = Some(SemanticColorRole::Text);
        st.interaction.hovered.background = Some(SemanticColorRole::Hover);
        st.interaction.hovered.border = Some(SemanticColorRole::BorderStrong);
    }
    st
}

struct CapsuleContent {
    dot: Option<AnyView>,
    glyph: nana_ui::runtime::Icon,
    text: Option<AnyView>,
}

fn status_capsule(
    key: &'static str,
    accessible_label: String,
    compact: bool,
    content: CapsuleContent,
    active: impl Fn() -> bool + Send + Sync + 'static,
    highlighted: impl Fn() -> bool + Send + Sync + 'static,
    on_press: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let mut row_items: Vec<AnyView> = Vec::new();
    if let Some(dot) = content.dot {
        row_items.push(dot);
    }
    row_items.push(widget(IconGlyph::new(content.glyph).size(icon::SM).decorative()).into_any());
    if !compact && let Some(text) = content.text {
        row_items.push(text);
    }
    let row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center),
    )
    .children(row_items);
    let b = Button::new("")
        .accessible_name(accessible_label)
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Small)
        .style(status_capsule_style(false, false, compact));
    widget(b)
        .key(key)
        .bind(move |b: &mut Button| {
            let style = status_capsule_style(active(), highlighted(), compact);
            if b.style != style {
                b.style = style;
            }
        })
        .children(row)
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_press()))
        .into_any()
}

fn toggle_popup_msg(ui: Ui, panel: InputPopupPanel) -> Msg {
    let next = if ui.input_popup.get_untracked() == panel {
        InputPopupPanel::None
    } else {
        panel
    };
    ui.input_popup.set(next);
    Msg::Window(WindowMsg::SetInputPopup(next))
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
    let label = ui.now_t(label_key);
    let text = Some(
        widget(Text::new(label.clone()).decorative().style(Type::Micro.style())).into_any(),
    );
    status_capsule(
        key,
        label,
        compact,
        CapsuleContent {
            dot: None,
            glyph,
            text,
        },
        move || crate::ui::effective_input_popup(ui) == panel,
        move || coach.is_some_and(|t| super::onboarding::is_target(ui, t)),
        move || toggle_popup_msg(ui, panel),
    )
}

fn chat_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let dot = widget(kit::dot_frame())
        .bind(move |s: &mut Stack| {
            *s = kit::dot_frame().surface(super::super::danmaku::chat_tone(ui).role());
        })
        .into_any();
    let short_label = ui.now_t("dock-tab-chat");
    let full_label = ui.now_t("window-chat");
    let text = Some(
        widget(Text::new(short_label).decorative().style(Type::Micro.style())).into_any(),
    );
    status_capsule(
        "input-status-chat",
        full_label,
        compact,
        CapsuleContent {
            dot: Some(dot),
            glyph: ti::MESSAGES,
            text,
        },
        move || ui.input_chat_open.get(),
        move || super::onboarding::is_target(ui, super::onboarding::CoachTarget::ToolsAndMore),
        || Msg::Chat(ChatMsg::Toggle),
    )
}

fn appearance_status_capsule(ui: Ui, compact: bool) -> AnyView {
    dynamic(
        move || {
            (
                ui.locale.get(),
                ui.settings.with(|s| s.skin.id.clone()),
                ui.skins.with(|rows| rows.len()),
            )
        },
        move |(_, _, _)| {
            let skin_name = super::top_bar::active_skin_name(ui);
            let accessible = format!("{} · {skin_name}", ui.now_t("wb-appearance"));
            let mut label_style = Type::Micro.style();
            Arc::make_mut(&mut label_style.layout).max_width =
                Some(LengthSpec::Px(SKIN_LABEL_MAX_W));
            let text = Some(
                widget(Text::new(skin_name).decorative().style(label_style).truncating())
                    .into_any(),
            );
            status_capsule(
                "input-status-appearance",
                accessible,
                compact,
                CapsuleContent {
                    dot: None,
                    glyph: ti::PALETTE,
                    text,
                },
                move || crate::ui::effective_input_popup(ui) == InputPopupPanel::Appearance,
                move || {
                    super::onboarding::is_target(ui, super::onboarding::CoachTarget::Appearance)
                },
                move || toggle_popup_msg(ui, InputPopupPanel::Appearance),
            )
        },
    )
    .into_any()
}

fn output_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let dot = widget(kit::dot_frame())
        .bind(move |s: &mut Stack| {
            *s = kit::dot_frame().surface(super::top_bar::output_tone(ui).role());
        })
        .into_any();
    let label = ui.now_t("wb-output");
    let text = Some(
        widget(Text::new(label.clone()).decorative().style(Type::Micro.style())).into_any(),
    );
    status_capsule(
        "input-status-output",
        label,
        compact,
        CapsuleContent {
            dot: Some(dot),
            glyph: ti::BROADCAST,
            text,
        },
        move || crate::ui::effective_input_popup(ui) == InputPopupPanel::Output,
        move || super::onboarding::is_target(ui, super::onboarding::CoachTarget::Output),
        move || toggle_popup_msg(ui, InputPopupPanel::Output),
    )
}

/// Bottom status & action bar: bordered status capsules (`弹幕对话`, `窗口`,
/// `外观`, `直播输出`, `设置`, `玩法指南`), status/reply bar, character picker, and Send.
pub(super) fn footer(ui: Ui) -> AnyView {
    dynamic(
        move || (ui.locale.get(), ui.input_width.get() < COMPACT_FOOTER_BELOW),
        move |(_, compact)| {
            let compact = *compact;

            let send_btn_raw = Button::new(ui.now_t("tb-send"))
                .icon(ti::SEND)
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small);
            let send_base = send_btn_raw.style.clone();
            let send_btn = widget(send_btn_raw)
                .key("input-footer-send")
                .bind(move |b: &mut Button| {
                    let hl =
                        super::onboarding::is_target(ui, super::onboarding::CoachTarget::Composer);
                    let next = if hl {
                        send_base
                            .clone()
                            .ring(SemanticColorRole::Accent, super::onboarding::COACH_RING)
                    } else {
                        send_base.clone()
                    };
                    if b.style != next {
                        b.style = next;
                    }
                })
                .on_cx(move |_, _: &Activate, cx| {
                    super::super::motion::press(cx, ui.reduced_motion.get_untracked());
                    cx.dispatch_program_all(Msg::Core(Cmd::Send));
                });

            let left_group = widget(
                Stack::row(0.0)
                    .gap_step(gap::step::HAIR)
                    .align(AlignSpec::Center)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((
                chat_status_capsule(ui, compact),
                popup_status_capsule(
                    ui,
                    "input-status-windows",
                    ti::APP_WINDOW,
                    "wb-windows",
                    InputPopupPanel::Windows,
                    Some(super::onboarding::CoachTarget::Output),
                    compact,
                ),
                super::top_bar::unlock_badge_button(ui),
                appearance_status_capsule(ui, compact),
                output_status_capsule(ui, compact),
                popup_status_capsule(
                    ui,
                    "input-status-settings",
                    ti::ADJUSTMENTS,
                    "wb-settings",
                    InputPopupPanel::QuickSettings,
                    None,
                    compact,
                ),
                popup_status_capsule(
                    ui,
                    "input-status-playbook",
                    ti::COMPASS,
                    "wb-playbook",
                    InputPopupPanel::Playbook,
                    Some(super::onboarding::CoachTarget::ToolsAndMore),
                    compact,
                ),
            ));

            let bar = widget(
                Stack::bar(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill)
                    .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.height = Some(LengthSpec::Px(0.0));
                        l.min_height = Some(LengthSpec::Px(0.0));
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                    }),
            )
            .children((left_group, status_content(ui), character_picker(ui), send_btn));

            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .height(LengthSpec::Px(crate::windows::INPUT_ACTIONS_H))
                    .surface(SemanticColorRole::Surface)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .key("input-actions")
            .children((crate::ui::kit::rule(), bar))
            .into_any()
        },
    )
    .into_any()
}
