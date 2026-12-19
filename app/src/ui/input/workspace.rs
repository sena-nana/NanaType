//! Bottom status & action row inside the IM composer card, plus shared phrase
//! list and sticker drop handler.

use super::top_bar::{CapsuleTone, status_capsule_bound, toggle_popup_msg};
use super::*;
use crate::msg::{EditorMsg, StickerMsg, WindowMsg};
use crate::ui::InputPopupPanel;
use crate::ui::kit::{gap, inset};
use nanatype_settings::InputMode;

/// Width below which the Mode capsule inside the composer card folds its label into a tooltip.
const COMPACT_MODE_BELOW: f32 = 420.0;

/// Persist control-group fold state in `Settings.input.folded_controls`.
pub(super) fn dock_to(_ui: Ui, folded_controls: u8) -> Msg {
    Msg::Window(WindowMsg::Dock(folded_controls))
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
                if ui.input.popup.get_untracked() != InputPopupPanel::Stickers {
                    InputPopupPanel::Stickers.show(cx);
                }
            }
            nana_ui::runtime::FileDropEvent::Dropped { paths, .. } => {
                InputPopupPanel::Stickers.show(cx);
                cx.dispatch_program_all(Msg::Sticker(StickerMsg::ImportFolders(paths.to_vec())));
            }
            nana_ui::runtime::FileDropEvent::Left => {}
        },
    );
}

/// A phrase as a card: its name, and the start of what it puts in. One that
/// goes straight on stream says so, and a bound hotkey shows beside the name,
/// so a click never sends what the streamer meant only to insert.
fn phrase_card(ui: Ui, index: usize, phrase: &nanatype_settings::QuickPhrase) -> AnyView {
    use crate::ui::kit::Tone;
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
    if phrase.send {
        st.border = Some(SemanticColorRole::Warning);
        st.interaction.hovered.border = Some(SemanticColorRole::Warning);
    } else {
        st.interaction.hovered.border = Some(SemanticColorRole::Accent);
    }
    st.interaction.hovered.background = Some(SemanticColorRole::Selected);
    let preview = phrase.markup.replace(['\r', '\n'], " ");
    let hotkey = phrase
        .hotkey
        .as_ref()
        .map(|h| h.label(crate::ui::META_LABEL));
    let send_label = ui.now_t("dock-phrase-sends");
    let mut accessible = phrase.label.clone();
    if phrase.send {
        accessible.push_str(" · ");
        accessible.push_str(&send_label);
    }
    if let Some(h) = &hotkey {
        accessible.push_str(" · ");
        accessible.push_str(h);
    }
    let mut name_style = crate::ui::kit::Type::Strong.style();
    {
        let l = Arc::make_mut(&mut name_style.layout);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    let header = widget(
        Stack::row(0.0)
            .gap_step(gap::step::TIGHT)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children((
        widget(
            Text::new(phrase.label.clone())
                .decorative()
                .style(name_style)
                .truncating(),
        ),
        hotkey.map(|h| kit::badge(h, Tone::Neutral)),
        phrase.send.then(|| kit::badge(send_label, Tone::Warning)),
    ));
    widget(
        Button::new("")
            .accessible_name(accessible)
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
            header,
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

/// Saved phrases, with search and a unified footer link to Settings to add or edit them.
pub(super) fn phrases(ui: Ui) -> AnyView {
    let query = signal(String::new());
    let open_assets_settings = move || {
        Msg::Window(WindowMsg::SettingsTarget {
            route: super::super::settings::SettingsRoute::AssetsVoice(
                super::super::settings::AssetsVoiceTab::Assets,
            ),
            advanced: false,
        })
    };
    dynamic(
        move || {
            (
                ui.chrome.locale.get(),
                ui.chrome.settings.with(|s| s.assets.phrases.is_empty()),
            )
        },
        move |&(_, empty)| {
            let list = dynamic(
                move || {
                    (
                        ui.chrome.locale.get(),
                        query.get(),
                        ui.chrome.settings.with(|s| s.assets.phrases.clone()),
                    )
                },
                move |(_, q, phrases)| {
                    if phrases.is_empty() {
                        let empty_cta = widget(
                            Button::new(ui.now_t("dock-phrases-manage"))
                                .kind(ButtonKind::Primary)
                                .size(ControlSize::Small),
                        )
                        .key("input-phrases-empty-manage")
                        .on_cx(move |_, _: &Activate, cx| {
                            InputPopupPanel::None.show(cx);
                            cx.dispatch_program_all(open_assets_settings());
                        })
                        .into_any();
                        return crate::ui::kit::empty_card_with_action_view(
                            ui,
                            ti::QUOTE,
                            "empty-phrases",
                            "wb-phrases-empty-hint",
                            empty_cta,
                        );
                    }
                    let q = q.trim().to_lowercase();
                    let cards: Vec<AnyView> = phrases
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| {
                            q.is_empty()
                                || p.label.to_lowercase().contains(&q)
                                || p.markup.to_lowercase().contains(&q)
                        })
                        .map(|(i, p)| phrase_card(ui, i, p))
                        .collect();
                    if cards.is_empty() {
                        return crate::ui::kit::empty_card(
                            ui,
                            ti::SEARCH,
                            "wb-phrases-search-empty",
                            "wb-phrases-search-empty-body",
                        );
                    }
                    widget(
                        Stack::column(0.0)
                            .gap_step(gap::step::TIGHT)
                            .width(LengthSpec::Fill),
                    )
                    .children(cards)
                    .into_any()
                },
            );
            let search = kit::search_input(query)
                .placeholder(ui.now_t("wb-phrases-search"))
                .accessible_name(ui.now_t("wb-phrases-search"))
                .input_key("input-dock-phrase-search");
            let body = widget(
                Stack::column(0.0)
                    .gap_step(gap::step::CONTROL)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                    }),
            )
            .children((
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::TIGHT)
                        .align(AlignSpec::Center)
                        .width(LengthSpec::Fill),
                )
                .visible(move || !ui.chrome.settings.with(|s| s.assets.phrases.is_empty()))
                .children(
                    widget(Stack::row(0.0).with_layout(|l| {
                        l.flex_grow = Some(1.0);
                        l.flex_shrink = Some(1.0);
                        l.min_width = Some(LengthSpec::Px(0.0));
                    }))
                    .children(search),
                ),
                list,
            ))
            .into_any();
            let footer = (!empty).then(|| {
                widget(
                    Stack::row(0.0)
                        .width(LengthSpec::Fill)
                        .align(AlignSpec::Center),
                )
                .children((
                    kit::spacer(),
                    kit::settings_link_button(ui.now_t("dock-phrases-manage"), move |cx| {
                        InputPopupPanel::None.show(cx);
                        cx.dispatch_program_all(open_assets_settings());
                    })
                    .key("input-phrases-manage"),
                ))
                .into_any()
            });
            super::top_bar::overlay_card_shell_with_footer("input-popup-phrases", body, footer)
        },
    )
    .into_any()
}

/// Active speaker / character popover trigger in the bottom-right action group.
fn character_button(ui: Ui, compact: bool) -> AnyView {
    let tip_text = move || {
        let name = ui
            .chrome
            .settings
            .with(|s| s.general.active_character().name);
        if name.trim().is_empty() {
            ui.now_t("wb-character-tooltip")
        } else {
            ui.tr("input-character", &[("name", name.into())])
        }
    };
    let initial_tip = tip_text();
    let active = nana_ui::runtime::view::computed(move || {
        super::popup::is_panel_active(ui, InputPopupPanel::Character)
    });
    let show_dot = move || {
        ui.chrome.settings.with(|s| {
            s.general.characters.len() > 1 || s.general.active_character().color.is_some()
        })
    };
    let dot = Some(
        widget(kit::dot_frame().surface(SemanticColorRole::Accent))
            .visible(show_dot)
            .bind(move |s: &mut Stack| {
                s.layout_mut().paint_colors.background = ui
                    .chrome
                    .settings
                    .with(|st| st.general.active_character().color)
                    .map(|c| nana_ui_core::PaintColor::srgb(crate::ui::c(c)));
            })
            .into_any(),
    );
    let label = (!compact).then(|| {
        widget(
            Text::new("")
                .decorative()
                .style({
                    let mut st = Type::Micro.style();
                    Arc::make_mut(&mut st.layout).max_width =
                        Some(LengthSpec::Px(super::top_bar::SKIN_LABEL_MAX_W));
                    st
                })
                .truncating(),
        )
        .bind(move |t: &mut Text| {
            let name = ui
                .chrome
                .settings
                .with(|s| s.general.active_character().name);
            let trimmed = name.trim();
            let (display, role) = if trimmed.is_empty() {
                (
                    ui.now_t("wb-character-unnamed"),
                    (!active.get()).then_some(SemanticColorRole::Muted),
                )
            } else {
                (trimmed.to_owned(), None)
            };
            if t.value != display {
                t.value = display;
            }
            if t.style.foreground != role {
                t.style.foreground = role;
            }
        })
        .into_any()
    });
    let trigger = status_capsule_bound(
        "input-character-picker",
        compact,
        dot,
        move || ti::USER,
        tip_text,
        label,
        move || {
            if active.get() {
                CapsuleTone::Active
            } else if super::onboarding::is_target(ui, super::onboarding::CoachTarget::Appearance) {
                CapsuleTone::Highlighted
            } else {
                CapsuleTone::Normal
            }
        },
        move || toggle_popup_msg(ui, InputPopupPanel::Character),
    );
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
        super::popup::is_panel_active(ui, InputPopupPanel::Mode)
    });
    let initial_mode = ui.chrome.settings.with_untracked(|s| s.general.input_mode);
    let (_, initial_short, initial_full) = mode_capsule_parts(initial_mode);
    let initial_accessible = format!("{} · {}", ui.now_t("wb-mode-title"), ui.now_t(initial_full));
    let text = Some(
        widget(
            Text::new(ui.now_t(initial_short))
                .decorative()
                .style(Type::Micro.style()),
        )
        .bind(move |t: &mut Text| {
            let mode = ui.chrome.settings.with(|s| s.general.input_mode);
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
            let mode = ui.chrome.settings.with(|s| s.general.input_mode);
            mode_capsule_parts(mode).0
        },
        move || {
            let mode = ui.chrome.settings.with(|s| s.general.input_mode);
            let (_, _, full_key) = mode_capsule_parts(mode);
            format!("{} · {}", ui.now_t("wb-mode-title"), ui.now_t(full_key))
        },
        text,
        move || {
            let mode = ui.chrome.settings.with(|s| s.general.input_mode);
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
    let editor = ui.editor;
    let chrome = ui.chrome;
    dynamic(
        move || {
            (
                chrome.locale.get(),
                ui.input.width.get() < COMPACT_MODE_BELOW,
            )
        },
        move |(_, compact_mode)| {
            let compact_mode = *compact_mode;
            let initial_mode = chrome.settings.with_untracked(|s| s.general.input_mode);
            let initial_send_key = if initial_mode == InputMode::Mirror {
                "tb-send-mirror"
            } else {
                "tb-send"
            };
            let send_btn_raw = Button::new(chrome.now_t(initial_send_key))
                .icon(ti::SEND)
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small);
            let send_base = send_btn_raw.style.clone();
            let send_btn = widget(send_btn_raw)
                .key("input-footer-send")
                .bind(move |b: &mut Button| {
                    b.disabled = !editor.composing.get() && editor.draft.with(|d| d.is_blank());
                    let mode = chrome.settings.with(|s| s.general.input_mode);
                    let send_key = if mode == InputMode::Mirror {
                        "tb-send-mirror"
                    } else {
                        "tb-send"
                    };
                    let label = chrome.now_t(send_key);
                    if b.label != label {
                        b.label = label;
                    }
                    let hl = !b.disabled
                        && super::onboarding::is_target(
                            ui,
                            super::onboarding::CoachTarget::Composer,
                        );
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
                    super::super::motion::press(cx, ui.chrome.reduced_motion.get_untracked());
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
                super::script::empty_pill(ui),
                mode_status_capsule(ui, compact_mode),
                character_button(ui, compact_mode),
                send_btn,
            ))
            .into_any()
        },
    )
    .into_any()
}
