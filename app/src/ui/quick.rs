//! The quick input bar: the summon hotkey's one plain-text line, with no
//! toolbar or panels. The configured send shortcut sends the line as typed
//! (never as markup); Esc, or leaving the bar, hides it.

use std::sync::Arc;

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{EntityRef, IntoView, WithRefs, entity_ref, widget, with_refs};
use nana_ui::runtime::{
    Activate, IconButton, IconGlyph, Stack, TextChanged, TextInput, TextSubmitted,
};
use nana_ui_core::ControlSize;
use nana_ui_core::{AlignSpec, RadiusTier, SemanticColorRole};
use nanatype_settings::Hotkey;

use super::Ui;
use crate::msg::Msg;
use crate::ui::kit::{self, gap, icon, inset};

pub type QuickRef = EntityRef<TextInput>;

fn placeholder_for(ui: Ui) -> String {
    match ui.settings.with_untracked(|s| s.hotkeys.input.send.clone()) {
        Some(h) if h == Hotkey::bare("Enter") => ui.now_t("quick-placeholder"),
        Some(h) => ui.tr(
            "quick-placeholder-key",
            &[("key", h.label(super::META_LABEL).into())],
        ),
        None => ui.now_t("quick-placeholder-unbound"),
    }
}

/// The bar. Returns its field, for the host's Esc key and focus.
pub fn quick_window(ui: Ui) -> WithRefs<impl IntoView, QuickRef> {
    let field = entity_ref::<TextInput>();
    let mut input = kit::text_input("").placeholder(placeholder_for(ui)).size(ControlSize::Large);
    // Flush with the bar: the window itself is the field.
    input.style.border = None;
    input.style.background = None;
    input.style.interaction = Default::default();
    {
        let l = Arc::make_mut(&mut input.style.layout);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(nana_ui_core::LengthSpec::Px(0.0));
    }
    let view = widget(
        Stack::fill_row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .border(SemanticColorRole::Border, kit::HAIRLINE)
            .radius(RadiusTier::Full),
    )
    .key("quick-window")
    .bind(move |bar: &mut Stack| {
        // Keep the field and its keyboard target alive at every setting, while
        // fading the complete bar for a predictable visual result.
        bar.layout_mut().opacity = Some(
            ui.settings
                .with(|s| s.general.quick_opacity)
                .clamp(0.0, 1.0),
        );
    })
    .children((
        widget({
            let mut g = IconGlyph::new(ti::MESSAGE).size(icon::LG).decorative();
            std::sync::Arc::make_mut(&mut g.style.layout).flex_shrink = Some(0.0);
            g
        })
        .bind(|g: &mut IconGlyph| {
            g.style.foreground = Some(SemanticColorRole::Accent);
        }),
        widget(input)
            .entity_ref(field)
            .key("quick-field")
            .bind(move |input: &mut TextInput| {
                let text = ui.quick_text.get();
                if input.state.value.as_ref() != text.as_str() {
                    input.state.replace_value(text);
                }
            })
            .on(move |e: &TextChanged| ui.quick_text.set(e.value.to_string()))
            .on_cx(move |_, _: &TextSubmitted, cx| {
                let sends_on_enter = ui.settings.with_untracked(|s| {
                    s.hotkeys.input.send.as_ref() == Some(&Hotkey::bare("Enter"))
                });
                if sends_on_enter {
                    cx.dispatch_program_all(Msg::QuickSend(ui.quick_text.get_untracked()));
                }
            }),
        widget(
            IconButton::new(ti::SEND, ui.now_t("tb-send"))
                .size(ControlSize::Small)
                .with_tooltip(ui.now_t("tb-send")),
        )
        .key("quick-send")
        .bind(move |b: &mut IconButton| {
            b.disabled = ui.quick_text.with(|t| t.trim().is_empty());
        })
        .on_cx(move |_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::QuickSend(ui.quick_text.get_untracked()));
        }),
    ));
    with_refs(view, field)
}
