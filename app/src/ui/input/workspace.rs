//! Bottom status & action row inside the IM composer card, plus shared phrase
//! list and sticker drop handler.

use super::top_bar::{CapsuleTone, status_capsule_bound, toggle_popup_msg};
use super::*;
use crate::msg::{ChatMsg, EditorMsg, StickerMsg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{gap, inset};
use nanatype_settings::{InputDockLayout, InputMode};

/// Width below which the Mode capsule inside the composer card folds its label into a tooltip.
const COMPACT_MODE_BELOW: f32 = 420.0;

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
                    InputPopupPanel::Stickers.show(ui, cx);
                }
            }
            nana_ui::runtime::FileDropEvent::Dropped { paths, .. } => {
                InputPopupPanel::Stickers.show(ui, cx);
                cx.dispatch_program_all(Msg::Sticker(StickerMsg::ImportFolders(paths.to_vec())));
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
        l.padding_top = Some(LengthSpec::Px(inset::TIGHT));
        l.padding_bottom = Some(LengthSpec::Px(inset::TIGHT));
        l.min_width = Some(LengthSpec::Px(0.0));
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
            .size(ControlSize::Small)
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
                    .style(crate::ui::kit::Type::Caption.style())
                    .color(SemanticColorRole::Muted)
                    .truncating(),
            ),
        )),
    )
    .on_cx(move |_, _: &Activate, cx| {
        cx.dispatch_program_all(Msg::Editor(EditorMsg::InsertPhrase(index)));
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
        .on_cx(move |_, _: &Activate, cx| {
            InputPopupPanel::None.show(ui, cx);
            cx.dispatch_program_all(Msg::Window(WindowMsg::SettingsTarget {
                page: super::super::settings::Page::AssetsVoice,
                subtab: 0,
                advanced: false,
            }));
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
        .visible(move || !ui.settings.with(|s| s.assets.phrases.is_empty()))
        .children((widget(Stack::spacer()), manage())),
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

/// Active speaker / character popover trigger in the bottom-right action group.
fn character_button(ui: Ui) -> AnyView {
    let tip_text = move || {
        let name = ui.settings.with(|s| s.general.active_character().name);
        if name.trim().is_empty() {
            ui.now_t("wb-character-tooltip")
        } else {
            ui.tr("input-character", &[("name", name.into())])
        }
    };
    let initial_tip = tip_text();
    let btn = IconButton::new(ti::USER, initial_tip.clone())
        .size(ControlSize::Small)
        .with_tooltip(initial_tip.clone());
    let base_style = btn.style.clone();
    let selected = nana_ui::runtime::view::computed(move || {
        crate::ui::effective_input_popup(ui) == InputPopupPanel::Character
    });
    let trigger = widget(btn)
        .key("input-character-picker")
        .bind(move |b: &mut IconButton| {
            let on = selected.get();
            if b.selected != on {
                b.selected = on;
            }
            let tip_label = tip_text();
            let arc: Arc<str> = tip_label.into();
            if b.label != arc {
                b.label = Arc::clone(&arc);
            }
            b.tooltip = if on {
                None
            } else {
                Some(nana_ui::runtime::IconButtonTooltip {
                    label: arc,
                    config: Default::default(),
                })
            };
            let hl = super::onboarding::is_target(ui, super::onboarding::CoachTarget::Appearance);
            super::toolbar::apply_coach_highlight(b, &base_style, hl);
        })
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(toggle_popup_msg(ui, InputPopupPanel::Character));
        })
        .into_any();
    super::popup::single_popover(
        ui,
        InputPopupPanel::Character,
        initial_tip,
        nana_ui::runtime::PopoverPlacement::Top,
        nana_ui::runtime::PopoverAlignment::End,
        trigger,
    )
}

fn mode_capsule_parts(mode: InputMode) -> (nana_ui::runtime::Icon, &'static str, &'static str) {
    match mode {
        InputMode::Compose => (ti::KEYBOARD, "mode-compose-short", "mode-compose"),
        InputMode::Mirror => (ti::BOLT, "mode-mirror-short", "mode-mirror"),
        InputMode::Script => (ti::FILE_TEXT, "mode-script-short", "mode-script"),
    }
}

fn mode_status_capsule(ui: Ui, compact: bool) -> AnyView {
    let active = nana_ui::runtime::view::computed(move || {
        crate::ui::effective_input_popup(ui) == InputPopupPanel::Mode
    });
    let initial_mode = ui.settings.with_untracked(|s| s.general.input_mode);
    let (_, initial_short, initial_full) = mode_capsule_parts(initial_mode);
    let initial_accessible = format!("{} · {}", ui.now_t("wb-mode-title"), ui.now_t(initial_full));
    let text = Some(
        widget(
            Text::new(ui.now_t(initial_short))
                .decorative()
                .style(Type::Micro.style()),
        )
        .bind(move |t: &mut Text| {
            let mode = ui.settings.with(|s| s.general.input_mode);
            let (_, short_key, _) = mode_capsule_parts(mode);
            let next = ui.now_t(short_key);
            if t.value != next {
                t.value = next;
            }
        })
        .into_any(),
    );
    let capsule = status_capsule_bound(
        "input-status-mode",
        compact,
        None,
        move || {
            let mode = ui.settings.with(|s| s.general.input_mode);
            mode_capsule_parts(mode).0
        },
        move || {
            let mode = ui.settings.with(|s| s.general.input_mode);
            let (_, _, full_key) = mode_capsule_parts(mode);
            format!("{} · {}", ui.now_t("wb-mode-title"), ui.now_t(full_key))
        },
        text,
        move || {
            let mode = ui.settings.with(|s| s.general.input_mode);
            if active.get() {
                CapsuleTone::Active
            } else if mode == InputMode::Mirror {
                CapsuleTone::Warning
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, InputPopupPanel::Mode),
    );
    super::popup::single_popover(
        ui,
        InputPopupPanel::Mode,
        initial_accessible,
        nana_ui::runtime::PopoverPlacement::Top,
        nana_ui::runtime::PopoverAlignment::End,
        capsule,
    )
}

/// Bottom action row inside the floating IM composer card: generous left/center
/// status/reply slot, and right-aligned mode capsule, character button, and Send.
pub(super) fn footer(ui: Ui) -> AnyView {
    dynamic(
        move || {
            (
                ui.locale.get(),
                ui.input_width.get() < COMPACT_MODE_BELOW,
                ui.settings.with(|s| s.general.input_mode),
            )
        },
        move |(_, compact_mode, mode)| {
            let compact_mode = *compact_mode;
            let send_key = if *mode == InputMode::Mirror {
                "tb-send-mirror"
            } else {
                "tb-send"
            };
            let send_btn_raw = Button::new(ui.now_t(send_key))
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

            widget(
                Stack::bar(0.0)
                    .gap_step(gap::step::TIGHT)
                    .width(LengthSpec::Fill)
                    .padding_step(inset::step::BAR_X, inset::step::TIGHT)
                    .align(AlignSpec::Center)
                    .with_layout(|l| {
                        l.min_height = Some(LengthSpec::Px(crate::windows::INPUT_ACTIONS_H));
                        l.flex_shrink = Some(0.0);
                    }),
            )
            .key("input-actions")
            .children((
                status_content(ui),
                mode_status_capsule(ui, compact_mode),
                character_button(ui),
                send_btn,
            ))
            .into_any()
        },
    )
    .into_any()
}
