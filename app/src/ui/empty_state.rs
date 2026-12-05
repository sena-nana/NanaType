//! Shared empty-state card component used across workbench, companion
//! windows, and settings pages.

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Activate, Button, EmptyState, Icon, NodeStyle};
use nana_ui_core::{ControlSize, LengthSpec, RadiusTier};

use super::Ui;
use crate::msg::{Msg, ScriptMsg, WindowMsg};
use crate::ui::kit::{self, inset};

/// Framed empty-state card with an icon tile, localized title, and localized body.
pub fn card(ui: Ui, icon: Icon, title_key: &str, body_key: &str) -> AnyView {
    card_inner(ui, icon, title_key, body_key, None)
}

/// Framed empty-state card with an icon tile, localized title, localized body,
/// and a primary 1-click action button.
pub fn card_with_action(
    ui: Ui,
    icon: Icon,
    title_key: &str,
    body_key: &str,
    action_label_key: &str,
    on_click_msg: impl Fn() -> Msg + Send + Sync + 'static,
) -> AnyView {
    let action = widget(
        Button::new(ui.now_t(action_label_key))
            .kind(ButtonKind::Primary)
            .size(ControlSize::Small),
    )
    .on_cx(move |_, _: &Activate, cx| cx.dispatch_program_all(on_click_msg()))
    .into_any();
    card_inner(ui, icon, title_key, body_key, Some(action))
}

/// Framed empty-state card with an icon tile, localized title, localized body,
/// and a caller-supplied action view (preserving custom keys and callbacks).
pub fn card_with_action_view(
    ui: Ui,
    icon: Icon,
    title_key: &str,
    body_key: &str,
    action: AnyView,
) -> AnyView {
    card_inner(ui, icon, title_key, body_key, Some(action))
}

fn card_inner(
    ui: Ui,
    icon: Icon,
    title_key: &str,
    body_key: &str,
    action: Option<AnyView>,
) -> AnyView {
    // NanaUI's empty state lays out the glyph, title, message and action;
    // the card only frames it. Its padding is the card inset on every side,
    // so a card in a narrow drawer stands no taller than its content needs.
    let mut style = NodeStyle::default();
    {
        let l = std::sync::Arc::make_mut(&mut style.layout);
        l.padding_left = Some(LengthSpec::Px(inset::CARD));
        l.padding_right = Some(LengthSpec::Px(inset::CARD));
        l.padding_top = Some(LengthSpec::Px(inset::CARD));
        l.padding_bottom = Some(LengthSpec::Px(inset::CARD));
    }
    let empty = widget(
        EmptyState::new(ui.now_t(title_key))
            .message(ui.now_t(body_key))
            .icon(icon)
            .style(style),
    );
    let empty = match action {
        Some(action) => empty.action(action),
        None => empty,
    };
    widget(
        kit::card_frame(RadiusTier::Lg)
            .width(LengthSpec::Fill)
            .with_layout(|l| l.min_width = Some(LengthSpec::Px(0.0))),
    )
    .children(empty)
    .into_any()
}

#[derive(Clone, Copy)]
enum EmptySettingsTarget {
    Assets,
    Platforms,
    Voice,
}

/// Isolated Settings target mapping so Wave 2B page consolidation routes directly.
fn settings_target(target: EmptySettingsTarget) -> WindowMsg {
    use crate::ui::settings::Page;
    let (page, subtab) = match target {
        EmptySettingsTarget::Assets => (Page::AssetsVoice, 0),
        EmptySettingsTarget::Platforms => (Page::DanmakuHistory, 0),
        EmptySettingsTarget::Voice => (Page::AssetsVoice, 1),
    };
    WindowMsg::SettingsTarget {
        page,
        subtab,
        advanced: false,
    }
}

/// Empty state for the Stickers drawer / Assets panel.
pub fn stickers(ui: Ui) -> AnyView {
    card_with_action(
        ui,
        ti::STICKER,
        "empty-stickers-title",
        "empty-stickers-body",
        "empty-stickers-action",
        || Msg::Window(settings_target(EmptySettingsTarget::Assets)),
    )
}

/// Empty state for the Quick Phrases drawer / list.
pub fn phrases(ui: Ui) -> AnyView {
    card_with_action(
        ui,
        ti::QUOTE,
        "empty-phrases-title",
        "empty-phrases-body",
        "empty-phrases-action",
        || Msg::Window(settings_target(EmptySettingsTarget::Assets)),
    )
}

/// Empty state / quick starter for text effects & rhythm markers.
pub fn effects(ui: Ui) -> AnyView {
    card_with_action(
        ui,
        ti::SPARKLES,
        "empty-effects-title",
        "empty-effects-body",
        "empty-effects-action",
        || Msg::PlaySample,
    )
}

/// Empty state for the live Chat window / panel.
pub fn chat(ui: Ui) -> AnyView {
    card_with_action(
        ui,
        ti::MESSAGES,
        "empty-chat-title",
        "empty-chat-body",
        "empty-chat-action",
        || Msg::Window(settings_target(EmptySettingsTarget::Platforms)),
    )
}

/// Empty state for the Script companion window / panel.
pub fn script(ui: Ui) -> AnyView {
    card_with_action(
        ui,
        ti::FILE_TEXT,
        "empty-script-title",
        "empty-script-body",
        "empty-script-action",
        || Msg::Script(ScriptMsg::OpenImport { edit: false }),
    )
}

/// Empty state for Voice dictation / TTS settings when unconfigured.
pub fn voice(ui: Ui) -> AnyView {
    card_with_action(
        ui,
        ti::MICROPHONE,
        "empty-voice-title",
        "empty-voice-body",
        "empty-voice-action",
        || Msg::Window(settings_target(EmptySettingsTarget::Voice)),
    )
}
