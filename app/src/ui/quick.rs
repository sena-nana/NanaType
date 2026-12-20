//! The quick input bar: the summon hotkey's one plain-text line, with no
//! toolbar or panels. The configured send shortcut sends the line as typed
//! (never as markup); Esc, or leaving the bar, hides it.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{
    AnyView, EntityRef, IntoView, WithRefs, computed, entity_ref, widget, with_refs,
};
use nana_ui::runtime::{
    Activate, Button, IconButton, IconGlyph, Stack, Text, TextChanged, TextInput, TextSubmitted,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, ElevationRole, LengthSpec, RadiusTier, SemanticColorRole};
use nanatype_settings::Hotkey;

use super::Ui;
use crate::msg::{GlobalAction, Msg};
use crate::ui::kit::{self, Type, float_shadow, gap, icon, inset};

const QUICK_SPEAKER_MAX_W: f32 = 96.0;

fn speaker_name_from(s: &nanatype_settings::Settings, ui: Ui) -> String {
    let name = s.general.active_character().name;
    let trimmed = name.trim();
    if trimmed.is_empty() {
        ui.now_t("wb-character-unnamed")
    } else {
        trimmed.to_owned()
    }
}

fn speaker_name(ui: Ui) -> String {
    ui.chrome.settings.with(|s| speaker_name_from(s, ui))
}

fn speaker_name_untracked(ui: Ui) -> String {
    ui.chrome
        .settings
        .with_untracked(|s| speaker_name_from(s, ui))
}

fn speaker_text(ui: Ui) -> AnyView {
    let mut st = Type::Micro.style();
    Arc::make_mut(&mut st.layout).max_width = Some(LengthSpec::Px(QUICK_SPEAKER_MAX_W));
    widget(
        Text::new(String::new())
            .decorative()
            .style(st)
            .color(SemanticColorRole::Muted)
            .truncating(),
    )
    .bind(move |t: &mut Text| {
        let next = speaker_name(ui);
        if t.value != next {
            t.value = next;
        }
    })
    .into_any()
}

pub type QuickRef = EntityRef<TextInput>;

fn placeholder_for(ui: Ui) -> String {
    let locale = ui.chrome.locale.get();
    match ui.chrome.settings.with(|s| s.hotkeys.input.send.clone()) {
        Some(h) if h == Hotkey::bare("Enter") => crate::ui::I18N.t_in(locale, "quick-placeholder"),
        Some(h) => crate::ui::I18N.tr_in(
            locale,
            "quick-placeholder-key",
            &[("key", h.label(super::META_LABEL).into())],
        ),
        None => crate::ui::I18N.t_in(locale, "quick-placeholder-unbound"),
    }
}

/// The bar. Returns its field, for the host's Esc key and focus.
pub fn quick_window(ui: Ui) -> WithRefs<impl IntoView, QuickRef> {
    let field = entity_ref::<TextInput>();
    let initial_placeholder =
        ui.chrome
            .settings
            .with_untracked(|s| match s.hotkeys.input.send.clone() {
                Some(h) if h == Hotkey::bare("Enter") => ui.now_t("quick-placeholder"),
                Some(h) => ui.tr(
                    "quick-placeholder-key",
                    &[("key", h.label(super::META_LABEL).into())],
                ),
                None => ui.now_t("quick-placeholder-unbound"),
            });
    let input = kit::text_input("")
        .placeholder(initial_placeholder.clone())
        .accessible_name(initial_placeholder)
        .size(ControlSize::Large);
    // Flush with the bar: the window itself is the field.
    let mut st = input.style.clone();
    st.set_border(None);
    st.set_background(None);
    st.interaction = Default::default();
    {
        let l = Arc::make_mut(&mut st.layout);
        l.border_width = Some(0.0);
        l.theme.border_width = None;
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(nana_ui_core::LengthSpec::Px(0.0));
    }
    let input = input.style(st);
    let quick_alerts = computed(move || {
        use nanatype_speech::textmatch::{Matcher, Options};
        let list = ui.chrome.settings.with(|s| {
            let t = &s.text_match;
            t.alert
                .then(|| (t.alert_words.clone(), t.skip_symbols))
                .filter(|(words, _)| !words.is_empty())
        });
        let Some((words, skip_symbols)) = list else {
            return Vec::new();
        };
        let matcher = Matcher::new(&words, Options { skip_symbols });
        ui.input.quick_text.with(|text| {
            matcher
                .found_words(text)
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
    });
    let view = widget(
        Stack::fill_row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .border(SemanticColorRole::Border, kit::HAIRLINE)
            .radius(RadiusTier::Full)
            .elevation(ElevationRole::Overlay),
    )
    .key("quick-window")
    .border(move || {
        Some(if quick_alerts.with(|a| !a.is_empty()) {
            SemanticColorRole::Warning
        } else {
            SemanticColorRole::Border
        })
    })
    .bind(move |bar: &mut Stack| {
        // Keep the field and its keyboard target alive at every setting, while
        // fading the complete bar for a predictable visual result.
        let (op0, op1) = nanatype_settings::INPUT_OPACITY;
        bar.layout_mut().opacity = Some(
            ui.chrome
                .settings
                .with(|s| s.general.quick_opacity)
                .clamp(op0, op1),
        );
    })
    .children((
        widget({
            let mut g = IconGlyph::new(ti::MESSAGE).size(icon::LG).decorative();
            std::sync::Arc::make_mut(&mut g.style.layout).flex_shrink = Some(0.0);
            g
        })
        .bind(move |g: &mut IconGlyph| {
            let has_alert = quick_alerts.with(|a| !a.is_empty());
            g.icon = if has_alert {
                ti::ALERT_TRIANGLE
            } else {
                ti::MESSAGE
            };
            g.style.set_foreground(Some(if has_alert {
                SemanticColorRole::Warning
            } else {
                SemanticColorRole::Accent
            }));
        }),
        widget(
            Stack::row(0.0)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .key("quick-character-tag")
        .visible(move || {
            ui.chrome.settings.with(|s| {
                s.general.characters.len() > 1
                    || !s.general.active_character().name.trim().is_empty()
            })
        })
        .children((
            {
                let mut st = Type::Micro.style();
                {
                    let l = Arc::make_mut(&mut st.layout);
                    l.padding_left = Some(LengthSpec::Px(inset::CHIP_X));
                    l.padding_right = Some(LengthSpec::Px(inset::CHIP_X));
                    l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
                    l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
                    l.flex_shrink = Some(0.0);
                    l.max_width = Some(LengthSpec::Px(QUICK_SPEAKER_MAX_W));
                }
                st.set_radius(Some(RadiusTier::Full));
                kit::FramePaint::CAPSULE.apply(&mut st);
                st.set_foreground(Some(SemanticColorRole::Muted));
                widget(
                    Button::new(speaker_name_untracked(ui))
                        .colors_from_style()
                        .accessible_name(ui.now_t("wb-character-tooltip"))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .style(st),
                )
                .visible(move || ui.chrome.settings.with(|s| s.general.characters.len() > 1))
                .bind(move |b: &mut Button| {
                    let next = speaker_name(ui);
                    if b.label != next {
                        b.label = next;
                    }
                })
                .on_cx(move |_, _: &Activate, cx| {
                    let next = ui.chrome.settings.with_untracked(|s| {
                        let len = s.general.characters.len();
                        (len > 1).then_some((s.general.character + 1) % len)
                    });
                    if let Some(idx) = next {
                        cx.dispatch_program_all(Msg::Hotkey(GlobalAction::Character(idx)));
                    }
                })
            },
            widget(
                Stack::row(0.0)
                    .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                    .surface(SemanticColorRole::Subtle)
                    .radius(RadiusTier::Full)
                    .align(AlignSpec::Center)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .visible(move || {
                ui.chrome.settings.with(|s| {
                    s.general.characters.len() <= 1
                        && !s.general.active_character().name.trim().is_empty()
                })
            })
            .children(speaker_text(ui)),
        )),
        widget(
            Stack::row(0.0)
                .padding_step(inset::step::CHIP_X, inset::step::CHIP_Y)
                .surface(SemanticColorRole::AccentSoft)
                .radius(RadiusTier::Full)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .key("quick-twitch-badge")
        .visible(move || ui.chat.twitch.with(|t| t.sending))
        .children(
            widget(
                Text::new(ui.now_t("wb-quick-twitch-badge"))
                    .style(Type::Micro.style())
                    .color(SemanticColorRole::AccentOnSoft),
            )
            .bind(move |t: &mut Text| {
                let next = crate::ui::I18N.t_in(ui.chrome.locale.get(), "wb-quick-twitch-badge");
                if t.value != next {
                    t.value = next;
                }
            }),
        ),
        widget(input)
            .entity_ref(field)
            .key("quick-field")
            .bind(move |input: &mut TextInput| {
                let text = ui.input.quick_text.get();
                if input.state.value.as_ref() != text.as_str() {
                    input.state.replace_value(text);
                }
                let next_placeholder: Arc<str> = placeholder_for(ui).into();
                if input.placeholder != next_placeholder {
                    input.placeholder = next_placeholder;
                }
            })
            .on(move |e: &TextChanged| ui.input.quick_text.set(e.value.to_string()))
            .on_cx(move |_, _: &TextSubmitted, cx| {
                let sends_on_enter = ui.chrome.settings.with_untracked(|s| {
                    s.hotkeys.input.send.as_ref() == Some(&Hotkey::bare("Enter"))
                });
                if sends_on_enter {
                    cx.dispatch_program_all(Msg::QuickSend(ui.input.quick_text.get_untracked()));
                }
            }),
        widget(
            IconButton::new(ti::SEND, ui.now_t("tb-send"))
                .kind(ButtonKind::Primary)
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("tb-send")),
        )
        .key("quick-send")
        .bind(move |b: &mut IconButton| {
            b.disabled = ui.input.quick_text.with(|t| t.trim().is_empty());
            let label: Arc<str> = crate::ui::I18N
                .t_in(ui.chrome.locale.get(), "tb-send")
                .into();
            if b.label != label {
                b.label = Arc::clone(&label);
            }
            let tip = Some(nana_ui::runtime::IconButtonTooltip {
                label,
                config: Default::default(),
            });
            if b.tooltip != tip {
                b.tooltip = tip;
            }
        })
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::QuickSend(ui.input.quick_text.get_untracked()));
        }),
    ));
    let outer = widget(Stack::fill_column(0.0).with_layout(|l| {
        l.padding_left = Some(LengthSpec::Px(float_shadow::PAD_X));
        l.padding_right = Some(LengthSpec::Px(float_shadow::PAD_X));
        l.padding_top = Some(LengthSpec::Px(float_shadow::PAD_TOP));
        l.padding_bottom = Some(LengthSpec::Px(float_shadow::PAD_BOTTOM));
    }))
    .children(view);
    with_refs(outer, field)
}
