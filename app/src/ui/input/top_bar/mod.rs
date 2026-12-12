//! Floating popup card views (`Windows`, `Appearance`, `Output`) and shared status helpers.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, computed, dynamic, signal, widget};
use nana_ui::runtime::{
    Activate, Button, FocusWithinChanged, IconButton, IconGlyph, NodeStyle, PopoverAlignment,
    PopoverPlacement, ScrollAxes, ScrollView, Stack, StatusBadge, Switch, Text, TextChanged,
    ToggleChanged,
};
use nana_ui_core::{
    AlignSpec, ControlSize, HitTestBehavior, LengthSpec, OverflowSpec, PointerEventsSpec,
    PositionSpec, RadiusTier, SemanticColorRole, StatusTone,
};
use nanatype_settings::{InputMode, Lock, Settings};

use super::Ui;
use crate::msg::{GlobalAction, Msg, ProfileMsg, WindowMsg};
use crate::ui::kit::{self, FramePaint, Tone, Type, gap, icon, inset};
use crate::ui::settings::{Page, controls};
use crate::ui::{I18N, InputPopupPanel, LinkState};
use crate::windows::WindowKind;

mod appearance;
mod lyrics;
mod output;
mod windows;

pub(super) use appearance::{appearance_card, character_card, mode_card};
pub(super) use lyrics::{lyrics_card, lyrics_status_capsule};
pub(super) use output::live_windows_card;
pub(super) use windows::title_bar;

/// Diameter of compact icon-only controls in the 36px `AppTitleBar`.
pub(super) const COMPACT_CAPSULE_TARGET: f32 = 26.0;
/// Horizontal padding inside a labeled status capsule.
const CAPSULE_PAD_X: f32 = inset::CHIP_X;
/// Badge dot offset inside compact status capsules.
const BADGE_DOT_OFFSET: f32 = inset::CHIP_Y;
pub(super) const SKIN_LABEL_MAX_W: f32 = 68.0;

/// Whether any broadcast overlay (`Display`, `History`, `Danmaku`) is locked.
pub(super) fn any_overlay_locked(s: &Settings) -> bool {
    s.overlays.any_locked()
}

pub(super) fn active_skin_name(ui: Ui) -> String {
    let id = ui.settings.with(|s| s.skin.id.clone());
    let locale = ui.locale.get();
    ui.media.skins.with(|rows| {
        rows.iter()
            .find(|r| r.id == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| ui.skin.with(|s| s.display_name(locale.tag())))
    })
}

pub(super) fn output_tone(ui: Ui) -> Tone {
    let display = ui.status.output.with(|s| s.display.clone());
    let obs = ui.status.links.with(|l| l.obs.clone());
    let states = [&display, &obs];
    if states.iter().any(|s| matches!(s, LinkState::Error(_))) {
        Tone::Danger
    } else if states.iter().any(|s| matches!(s, LinkState::Connected(_))) {
        Tone::Success
    } else if states
        .iter()
        .any(|s| matches!(s, LinkState::Connecting | LinkState::NeedsAuth))
    {
        Tone::Warning
    } else {
        Tone::Off
    }
}

pub(super) fn unlock_badge_button(ui: Ui) -> AnyView {
    let label = ui.now_t("wb-locked-unlock");
    let mut b = IconButton::new(ti::LOCK, label.clone())
        .colors_from_style()
        .size(ControlSize::Small)
        .with_tooltip(label);
    {
        let l = Arc::make_mut(&mut b.style.layout);
        l.width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.min_width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.min_height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
        l.padding_left = Some(LengthSpec::Px(0.0));
        l.padding_right = Some(LengthSpec::Px(0.0));
        l.padding_top = Some(LengthSpec::Px(0.0));
        l.padding_bottom = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(0.0);
    }
    b.style.radius = Some(RadiusTier::Full);
    FramePaint::WARNING.apply(&mut b.style);
    widget(b)
        .key("input-status-unlock")
        .visible(move || ui.settings.with(|s| any_overlay_locked(s)))
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(controls::edit(|s| {
                for o in [
                    &mut s.overlays.display,
                    &mut s.overlays.peer_display,
                    &mut s.overlays.history,
                    &mut s.overlays.danmaku,
                    &mut s.overlays.lyrics,
                ] {
                    o.lock = Lock::Interactive;
                }
            }));
        })
        .into_any()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CapsuleTone {
    Normal,
    Active,
    Highlighted,
    Warning,
}

fn apply_capsule_style(base: &NodeStyle, tone: CapsuleTone, compact: bool) -> NodeStyle {
    let mut st = base.clone();
    {
        let l = Arc::make_mut(&mut st.layout);
        if compact {
            l.width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.min_width = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.min_height = Some(LengthSpec::Px(COMPACT_CAPSULE_TARGET));
            l.padding_left = Some(LengthSpec::Px(0.0));
            l.padding_right = Some(LengthSpec::Px(0.0));
            l.padding_top = Some(LengthSpec::Px(0.0));
            l.padding_bottom = Some(LengthSpec::Px(0.0));
        } else {
            l.padding_left = Some(LengthSpec::Px(CAPSULE_PAD_X));
            l.padding_right = Some(LengthSpec::Px(CAPSULE_PAD_X));
            l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
            l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
        }
        l.flex_shrink = Some(0.0);
    }
    st.radius = Some(RadiusTier::Full);
    match tone {
        CapsuleTone::Active | CapsuleTone::Highlighted => super::popup::apply_active_frame(&mut st),
        CapsuleTone::Warning => FramePaint::WARNING.apply(&mut st),
        CapsuleTone::Normal if compact => {
            st.background = None;
            st.border = None;
            st.foreground = Some(SemanticColorRole::Muted);
            st.interaction.hovered.background = Some(SemanticColorRole::Hover);
            st.interaction.hovered.foreground = Some(SemanticColorRole::Text);
            st.interaction.hovered.border = None;
        }
        CapsuleTone::Normal => FramePaint::CAPSULE.apply(&mut st),
    }
    if tone == CapsuleTone::Highlighted {
        st = st.ring(SemanticColorRole::Accent, super::onboarding::COACH_RING);
    }
    st
}

pub(super) struct CapsuleContent {
    pub(super) dot: Option<AnyView>,
    pub(super) glyph: nana_ui::runtime::Icon,
    pub(super) text: Option<AnyView>,
}

pub(super) fn status_capsule(
    key: &'static str,
    accessible_label: String,
    compact: bool,
    content: CapsuleContent,
    tone: impl Fn() -> CapsuleTone + Send + Sync + 'static,
    on_press: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let glyph = content.glyph;
    status_capsule_bound(
        key,
        compact,
        content.dot,
        move || glyph,
        move || accessible_label.clone(),
        content.text,
        tone,
        on_press,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn status_capsule_bound(
    key: &'static str,
    compact: bool,
    dot: Option<AnyView>,
    glyph: impl Fn() -> nana_ui::runtime::Icon + Send + Sync + 'static,
    accessible: impl Fn() -> String + Send + Sync + 'static,
    text: Option<AnyView>,
    tone: impl Fn() -> CapsuleTone + Send + Sync + 'static,
    on_press: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    let tone = Arc::new(tone);
    if compact {
        let initial_label = accessible();
        let b = IconButton::new(glyph(), initial_label.clone())
            .colors_from_style()
            .size(ControlSize::Small)
            .with_tooltip(initial_label);
        let base = b.style.clone();
        let tone_read = Arc::clone(&tone);
        let btn = widget(b)
            .key(key)
            .bind(move |b: &mut IconButton| {
                let next_glyph = glyph();
                if b.icon != next_glyph {
                    b.icon = next_glyph;
                }
                let next_label: Arc<str> = accessible().into();
                if b.label != next_label {
                    b.label = Arc::clone(&next_label);
                }
                let current_tone = tone_read();
                let active = current_tone == CapsuleTone::Active;
                if b.expanded != Some(active) {
                    b.expanded = Some(active);
                }
                if b.selected != active {
                    b.selected = active;
                }
                let style = apply_capsule_style(&base, current_tone, true);
                if b.style != style {
                    b.style = style;
                }
                let tip = if active {
                    None
                } else {
                    Some(nana_ui::runtime::IconButtonTooltip {
                        label: next_label,
                        config: Default::default(),
                    })
                };
                if b.tooltip != tip {
                    b.tooltip = tip;
                }
            })
            .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_press()));
        if let Some(dot) = dot {
            let badge = widget(Stack::row(0.0).with_layout(|l| {
                l.position = PositionSpec::Absolute;
                l.offset_right = Some(LengthSpec::Px(BADGE_DOT_OFFSET));
                l.offset_top = Some(LengthSpec::Px(BADGE_DOT_OFFSET));
                l.pointer_events = Some(PointerEventsSpec::None);
            }))
            .children(dot);
            return widget(Stack::row(0.0).with_layout(|l| {
                l.position = PositionSpec::Relative;
                l.flex_shrink = Some(0.0);
            }))
            .children((btn, badge))
            .into_any();
        }
        return btn.into_any();
    }

    let mut row_items: Vec<AnyView> = Vec::new();
    if let Some(dot) = dot {
        row_items.push(dot);
    }
    let glyph_for_icon = Arc::new(glyph);
    let glyph_read = Arc::clone(&glyph_for_icon);
    let tone_for_icon = Arc::clone(&tone);
    row_items.push(
        widget(IconGlyph::new(glyph_for_icon()).size(icon::SM).decorative())
            .bind(move |g: &mut IconGlyph| {
                let next = glyph_read();
                if g.icon != next {
                    g.icon = next;
                }
                let role = match tone_for_icon() {
                    CapsuleTone::Active | CapsuleTone::Highlighted => {
                        SemanticColorRole::AccentOnSoft
                    }
                    CapsuleTone::Warning => SemanticColorRole::Warning,
                    CapsuleTone::Normal => SemanticColorRole::Muted,
                };
                if g.style.foreground != Some(role) {
                    g.style.foreground = Some(role);
                }
            })
            .into_any(),
    );
    if let Some(text) = text {
        row_items.push(text);
    }
    let row = widget(
        Stack::row(0.0)
            .gap_step(gap::step::HAIR)
            .align(AlignSpec::Center),
    )
    .children(row_items);
    let b = Button::new("")
        .accessible_name(accessible())
        .kind(ButtonKind::Ghost)
        .size(ControlSize::Small);
    let base = b.style.clone();
    widget(b.style(apply_capsule_style(&base, CapsuleTone::Normal, false)))
        .key(key)
        .bind(move |b: &mut Button| {
            let next_label = accessible();
            if b.accessible_name != next_label {
                b.accessible_name = next_label;
            }
            let current_tone = tone();
            let active = current_tone == CapsuleTone::Active;
            if b.expanded != Some(active) {
                b.expanded = Some(active);
            }
            let style = apply_capsule_style(&base, current_tone, false);
            if b.style != style {
                b.style = style;
            }
        })
        .children(row)
        .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_press()))
        .into_any()
}

pub(super) fn toggle_popup_msg(ui: Ui, panel: InputPopupPanel) -> Msg {
    panel.toggled(ui).show_msg()
}

/// Shared scrollable card shell for floating popup panels.
pub(super) fn overlay_card_shell(key: &'static str, body: AnyView) -> AnyView {
    overlay_card_shell_with_footer(key, body, None)
}

/// Shared scrollable card shell with an optional pinned bottom action bar.
pub(super) fn overlay_card_shell_with_footer(
    key: &'static str,
    body: AnyView,
    footer: Option<AnyView>,
) -> AnyView {
    let scroll = widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.min_height = Some(LengthSpec::Px(0.0));
        l.flex_shrink = Some(1.0);
    }))
    .children(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::CONTROL)
                .padding_step(inset::step::CARD, inset::step::PANEL)
                .width(LengthSpec::Fill),
        )
        .children(body),
    );

    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .surface(SemanticColorRole::Background)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(0.0));
                l.min_height = Some(LengthSpec::Px(0.0));
                l.flex_shrink = Some(1.0);
            }),
    )
    .key(key)
    .children((
        scroll,
        footer.map(|f| {
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .surface(SemanticColorRole::Surface)
                    .with_layout(|l| {
                        l.flex_shrink = Some(0.0);
                    }),
            )
            .children((
                kit::rule(),
                widget(
                    Stack::row(0.0)
                        .padding_step(inset::step::CARD, inset::step::BAR_Y)
                        .width(LengthSpec::Fill),
                )
                .children(f),
            ))
        }),
    ))
    .into_any()
}

fn switch_row(
    label: String,
    key: impl ToString,
    checked: impl Fn() -> bool + Send + Sync + 'static,
    on_toggle: impl Fn(bool) -> Msg + Send + Sync + 'static,
) -> AnyView {
    let initial = checked();
    let sw = widget(kit::compact_switch(initial).accessible_name(label.clone()))
        .key(key.to_string())
        .bind(move |s: &mut Switch| s.checked = checked())
        .on_cx(move |_, e: &ToggleChanged, cx| {
            cx.dispatch_program_all(on_toggle(e.checked));
        });
    widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .padding_step(inset::step::CARD, inset::step::COMPACT_ROW_Y)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_height = Some(LengthSpec::Px(kit::COMPACT_ROW_MIN_H))),
    )
    .children((
        widget(
            Text::new(label)
                .style({
                    let mut st = Type::Label.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })
                .truncating(),
        ),
        sw,
    ))
    .into_any()
}

#[cfg(test)]
mod tests {
    use super::windows::title_bar_with;
    use super::*;
    use crate::i18n::Locale;
    use nana_ui::runtime::{DocumentId, RuntimeDocument};
    use nana_ui_devtools::agent::RuntimeAgentSession;

    #[test]
    fn title_bar_fits_at_360px_for_both_windows_and_macos_chrome() {
        let skin = nanatype_theme::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        let mut settings = Settings::default();
        settings.general.onboarding_done = true;
        for native_controls in [false, true] {
            let ui = Ui::new(Arc::new(settings.clone()), skin.clone(), Locale::ZhCn);
            ui.input.width.set(360.0);
            let id = DocumentId::new(1).unwrap();
            let mut document = RuntimeDocument::new(id);
            document
                .context_mut()
                .set_theme_tokens(crate::ui::kit::theme::compile(false))
                .unwrap();
            document
                .context_mut()
                .mount_view_root(id, move || title_bar_with(ui, Some(native_controls)))
                .unwrap();
            let mut session = RuntimeAgentSession::new(document, 360, 36).unwrap();
            session.flush().unwrap();
            let nodes = session.accessibility_dump();
            let find = |key: &str| {
                &nodes
                    .iter()
                    .find(|n| {
                        n.agent_path
                            .as_deref()
                            .is_some_and(|p| p.rsplit('/').next() == Some(key))
                    })
                    .unwrap_or_else(|| panic!("missing {key} (native_controls={native_controls})"))
                    .bounds
            };
            let chat_toggle = find("input-chat-toggle");
            let filter = find("input-chat-filter");
            let pin = find("input-titlebar-pin");
            let output = find("input-status-output");
            let appearance = find("input-status-appearance");
            let settings_btn = find("input-status-settings");
            for (name, b) in [
                ("chat_toggle", chat_toggle),
                ("filter", filter),
                ("pin", pin),
                ("output", output),
                ("appearance", appearance),
                ("settings", settings_btn),
            ] {
                assert!(
                    b.width > 0.0 && b.height > 0.0 && b.x >= 0.0 && b.x + b.width <= 360.5,
                    "{name} clipped (native_controls={native_controls}): {b:?}"
                );
            }
            assert!(
                output.x > filter.x + filter.width + 4.0,
                "insufficient drag gap (native_controls={native_controls}): filter={filter:?}, output={output:?}"
            );
            assert!(
                pin.x > settings_btn.x + settings_btn.width,
                "pin should sit at trailing edge after settings (native_controls={native_controls}): settings={settings_btn:?}, pin={pin:?}"
            );
            if !native_controls {
                assert!(
                    (chat_toggle.x - inset::BAR_X).abs() <= 1.0,
                    "expected chat toggle left inset {}, got {}",
                    inset::BAR_X,
                    chat_toggle.x
                );
                let status = find("input-chat-status");
                assert!(
                    status.x >= chat_toggle.x + chat_toggle.width,
                    "expected danmaku status strip to follow chat toggle: toggle={chat_toggle:?}, status={status:?}"
                );
            }
        }
    }
}
