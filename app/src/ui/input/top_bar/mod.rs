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
use nanatype_settings::{InputMode, Settings};

use super::Ui;
use crate::msg::{GlobalAction, Msg, SettingsMsg, WindowMsg};
use crate::ui::kit::{self, FramePaint, Tone, Type, gap, icon, inset};
use crate::ui::settings::{LookPlaybackTab, SettingsRoute, StreamTab, controls};
use crate::ui::{I18N, InputPopupPanel, LinkState};

mod appearance;
mod lyrics;
mod output;
mod windows;

pub(super) use appearance::{appearance_card, character_card, mode_card};
pub(super) use lyrics::{lyrics_card, lyrics_tone};
pub(super) use output::live_output_card;
pub(super) use windows::title_bar;

/// Diameter of compact icon-only controls in the 36px `AppTitleBar`.
pub(super) const COMPACT_CAPSULE_TARGET: f32 = 26.0;
/// Horizontal padding inside a labeled status capsule.
const CAPSULE_PAD_X: f32 = inset::CHIP_X;
/// Badge dot offset inside compact status capsules.
const BADGE_DOT_OFFSET: f32 = inset::CHIP_Y;
pub(super) const SKIN_LABEL_MAX_W: f32 = 68.0;

/// Whether any broadcast overlay (display, history, danmaku, lyrics or a
/// custom scene) is locked.
pub(super) fn any_overlay_locked(s: &Settings) -> bool {
    s.overlays.any_locked()
}

pub(super) fn active_skin_name(ui: Ui) -> String {
    let id = ui.chrome.settings.with(|s| s.skin.id.clone());
    let locale = ui.chrome.locale.get();
    ui.media.skins.with(|rows| {
        rows.iter()
            .find(|r| r.id == id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| ui.display.skin.with(|s| s.display_name(locale.tag())))
    })
}

pub(super) fn output_tone(ui: Ui) -> Tone {
    let display = ui
        .status
        .output
        .with(|s| s.get(&crate::windows::OverlayId::Display).clone());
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
    let mut b =
        kit::capsule_icon_button(ti::LOCK, label, COMPACT_CAPSULE_TARGET).colors_from_style();
    FramePaint::WARNING.apply(&mut b.style);
    widget(b)
        .key("input-status-unlock")
        .visible(move || ui.chrome.settings.with(|s| any_overlay_locked(s)))
        .on_cx(|_, _: &Activate, cx| {
            cx.dispatch_program_all(Msg::Settings(SettingsMsg::SetOverlaysLockAll(false)));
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
    if compact {
        kit::apply_capsule_icon_layout(&mut st, COMPACT_CAPSULE_TARGET);
    } else {
        let l = Arc::make_mut(&mut st.layout);
        l.padding_left = Some(LengthSpec::Px(CAPSULE_PAD_X));
        l.padding_right = Some(LengthSpec::Px(CAPSULE_PAD_X));
        l.padding_top = Some(LengthSpec::Px(inset::CHIP_Y));
        l.padding_bottom = Some(LengthSpec::Px(inset::CHIP_Y));
        l.flex_shrink = Some(0.0);
        st.set_radius(Some(RadiusTier::Full));
    }
    match tone {
        CapsuleTone::Active | CapsuleTone::Highlighted => super::popup::apply_active_frame(&mut st),
        CapsuleTone::Warning => FramePaint::WARNING.apply(&mut st),
        CapsuleTone::Normal if compact => {
            st.set_background(None);
            st.set_border(None);
            st.set_foreground(Some(SemanticColorRole::Muted));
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
        let b = kit::capsule_icon_button(glyph(), initial_label, COMPACT_CAPSULE_TARGET)
            .colors_from_style();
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
                if g.style.foreground_role() != Some(role) {
                    g.style.set_foreground(Some(role));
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

/// Height a [`CardHead`] adds on top of a card's body: a small control,
/// the head's padding and its rule.
pub(in crate::ui) const CARD_HEAD_H: f32 = 28.0 + 2.0 * inset::BAR_Y + kit::HAIRLINE;

/// What a popup card shows in its head, pinned at its top whichever way
/// the popup opens: a glyph and a title naming the card, and on the right
/// its important actions (remove, lock, open its window) with the way to
/// its full settings last.
pub(in crate::ui) struct CardHead {
    glyph: nana_ui::runtime::Icon,
    title: String,
    bound_title: Option<Box<dyn Fn() -> String + Send + Sync>>,
    back: Option<AnyView>,
    actions: Vec<AnyView>,
}

impl CardHead {
    pub(in crate::ui) fn new(glyph: nana_ui::runtime::Icon, title: String) -> Self {
        Self {
            glyph,
            title,
            bound_title: None,
            back: None,
            actions: Vec::new(),
        }
    }

    /// A title that follows `read` (a scene's name, which can change while
    /// its card is open).
    pub(in crate::ui) fn title_with(
        mut self,
        read: impl Fn() -> String + Send + Sync + 'static,
    ) -> Self {
        self.bound_title = Some(Box::new(read));
        self
    }

    /// A control before the glyph, such as the way back to "More tools".
    pub(in crate::ui) fn back(mut self, back: impl IntoView) -> Self {
        self.back = Some(back.into_any());
        self
    }

    /// One of the card's actions, in the order added.
    pub(in crate::ui) fn action(mut self, action: impl IntoView) -> Self {
        self.actions.push(action.into_any());
        self
    }

    /// The way to the card's full settings, after its other actions: a filled
    /// text button labelled `label` that closes the popup and sends `msg`.
    pub(in crate::ui) fn settings(
        self,
        key: &'static str,
        label: String,
        msg: impl Fn() -> Msg + Send + 'static,
    ) -> Self {
        self.action(
            kit::settings_link_button(label, move |cx| {
                InputPopupPanel::None.show(cx);
                cx.dispatch_program_all(msg());
            })
            .key(key),
        )
    }

    fn view(self, key: &'static str) -> AnyView {
        let title = widget(
            Text::new(self.title)
                .style({
                    let mut st = Type::Strong.style();
                    let l = Arc::make_mut(&mut st.layout);
                    l.min_width = Some(LengthSpec::Px(0.0));
                    l.flex_grow = Some(1.0);
                    l.flex_shrink = Some(1.0);
                    st
                })
                .truncating(),
        )
        .key(format!("{key}-title"));
        let title = match self.bound_title {
            Some(read) => title
                .bind(move |t: &mut Text| {
                    let next = read();
                    if t.value != next {
                        t.value = next;
                    }
                })
                .into_any(),
            None => title.into_any(),
        };
        let actions = widget(
            Stack::row(0.0)
                .gap_step(gap::step::HAIR)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .key(format!("{key}-actions"))
        .children(self.actions);
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Fill)
                .surface(SemanticColorRole::Surface)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .key(format!("{key}-head"))
        .children((
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::TIGHT)
                    .align(AlignSpec::Center)
                    .padding_step(inset::step::CARD, inset::step::BAR_Y)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| {
                        l.min_height = Some(LengthSpec::Px(CARD_HEAD_H - kit::HAIRLINE));
                    }),
            )
            .children((
                self.back,
                widget(
                    IconGlyph::new(self.glyph)
                        .size(icon::SM)
                        .role(SemanticColorRole::Muted)
                        .decorative(),
                ),
                title,
                actions,
            )),
            kit::rule(),
        ))
        .into_any()
    }
}

/// A small icon action in a card's head, labelled and tooltipped with
/// `label`; `close` shuts the popup first (for actions that open something
/// else or take the card away).
pub(in crate::ui) fn head_action(
    key: &'static str,
    glyph: nana_ui::runtime::Icon,
    label: String,
    close: bool,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    widget(kit::icon_button_small(glyph, label, true))
        .key(key)
        .on_cx(move |_, _: &Activate, cx| {
            if close {
                InputPopupPanel::None.show(cx);
            }
            cx.dispatch_program_all(msg());
        })
        .into_any()
}

/// A destructive head action asked twice: the icon arms it, then the
/// question and its buttons take the head's right side.
pub(in crate::ui) fn head_confirm(
    ui: Ui,
    key: &'static str,
    glyph: nana_ui::runtime::Icon,
    label: String,
    question: String,
    msg: impl Fn() -> Msg + Send + 'static,
) -> AnyView {
    kit::confirm(
        *ui,
        question,
        label.clone(),
        move |armed| {
            widget(kit::icon_button_small(glyph, label, true))
                .key(key)
                .on(move |_: &Activate| armed.set(true))
                .into_any()
        },
        msg,
    )
}

/// Shared card shell for floating popup panels: `head` pinned at the top
/// and `body` scrolling under it.
pub(in crate::ui) fn overlay_card_shell(
    key: &'static str,
    head: CardHead,
    body: AnyView,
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
    card_frame(key, head, scroll.into_any())
}

/// The frame every popup card shares: `head` over `content`, which owns
/// its own scrolling.
pub(in crate::ui) fn card_frame(key: &'static str, head: CardHead, content: AnyView) -> AnyView {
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
    .children((head.view(key), content))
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
        let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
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

    #[test]
    fn appearance_capsule_shows_appearance_label_instead_of_skin_name() {
        let skin = nanatype_skin::SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
            .load("nanatype.halo")
            .unwrap()
            .skin;
        let mut settings = Settings::default();
        settings.general.onboarding_done = true;
        let ui = Ui::new(Arc::new(settings), skin.clone(), Locale::ZhCn);
        ui.input.width.set(600.0);
        let id = DocumentId::new(1).unwrap();
        let mut document = RuntimeDocument::new(id);
        document
            .context_mut()
            .set_theme_tokens(crate::ui::kit::theme::compile(false))
            .unwrap();
        document
            .context_mut()
            .mount_view_root(id, move || title_bar_with(ui, Some(false)))
            .unwrap();
        let mut session = RuntimeAgentSession::new(document, 600, 36).unwrap();
        session.flush().unwrap();

        let nodes = session.accessibility_dump();
        let appearance_btn = nodes
            .iter()
            .find(|n| {
                n.agent_path
                    .as_deref()
                    .is_some_and(|p| p.rsplit('/').next() == Some("input-status-appearance"))
            })
            .expect("missing input-status-appearance");
        let world = session.document().context().world();
        let texts: Vec<&str> = world
            .document_order(id)
            .into_iter()
            .filter_map(|node| {
                let text = world.text(node).filter(|t| !t.is_empty())?;
                let b = world.presentation_input_bounds(node)?;
                (b.width > 0.0
                    && b.x >= appearance_btn.bounds.x - 0.5
                    && b.x + b.width <= appearance_btn.bounds.x + appearance_btn.bounds.width + 0.5)
                    .then_some(text)
            })
            .collect();
        assert_eq!(texts, vec![ui.now_t("wb-appearance").as_str()]);
        assert_ne!(texts[0], skin.display_name(Locale::ZhCn.tag()));
    }

    #[test]
    fn card_head_settings_is_a_filled_text_button() {
        let id = DocumentId::new(1).unwrap();
        let mut document = RuntimeDocument::new(id);
        document
            .context_mut()
            .set_theme_tokens(crate::ui::kit::theme::compile(false))
            .unwrap();
        document
            .context_mut()
            .mount_view_root(id, || {
                card_frame(
                    "test-card",
                    CardHead::new(ti::ADJUSTMENTS, "Quick Settings".into()).settings(
                        "test-open-settings",
                        "Open full settings".into(),
                        || Msg::Window(WindowMsg::OpenSettings),
                    ),
                    widget(Stack::row(0.0)).into_any(),
                )
            })
            .unwrap();
        let mut session = RuntimeAgentSession::new(document, 440, 120).unwrap();
        session.flush().unwrap();

        let button = session
            .accessibility_dump()
            .into_iter()
            .find(|node| {
                node.agent_path
                    .as_deref()
                    .is_some_and(|path| path.rsplit('/').next() == Some("test-open-settings"))
            })
            .expect("missing settings button");
        assert_eq!(button.role, "button");
        assert_eq!(button.label.as_deref(), Some("Open full settings"));
        assert!(
            button.bounds.width > button.bounds.height,
            "settings action should be a text button: {:?}",
            button.bounds
        );
        let style = session
            .document()
            .context()
            .world()
            .computed_style(nana_ui::runtime::StableNodeId::new(button.id).unwrap())
            .expect("missing settings button style");
        assert!(
            style.background.is_some(),
            "settings text button should have a filled background"
        );
    }
}
