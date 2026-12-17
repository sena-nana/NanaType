use std::sync::Arc;

use nana_ui::runtime::view::{AnyView, IntoView, widget};
use nana_ui::runtime::{Stack, StatusBadge};
use nana_ui_core::StatusTone;

use crate::i18n::Locale;
use crate::output::OutputStatuses;
use crate::ui::{BliveFeedKind, I18N, LinkState, LinkStatus, Ui};

/// Period of a connecting badge's breath (ms).
const PULSE_MS: u64 = 1200;

/// Whether any link badge on the visible page is breathing, so the settings
/// window needs frames for it.
pub fn links_pulsing(ui: Ui) -> bool {
    !ui.chrome.reduced_motion.get_untracked()
        && matches!(
            ui.settings_ui.route.get_untracked().page(),
            crate::ui::settings::Page::DanmakuHistory | crate::ui::settings::Page::StreamExtend
        )
        && (ui.status.links.with_untracked(|l| l.any_connecting())
            || ui.status.output.with_untracked(|o| o.any_connecting())
            || ui.chat.source.with_untracked(|c| c.any_connecting()))
}

/// A link's state as a dot-and-text badge.
pub fn link_badge(
    ui: Ui,
    get: impl Fn(&LinkStatus) -> &LinkState + Send + Sync + Copy + 'static,
) -> AnyView {
    state_badge(ui, move || ui.status.links.with(|s| get(s).clone()))
}

/// An output sender's state as a dot-and-text badge.
pub fn output_badge(
    ui: Ui,
    get: impl Fn(&OutputStatuses) -> &LinkState + Send + Sync + Clone + 'static,
) -> AnyView {
    state_badge(ui, move || ui.status.output.with(|s| get(s).clone()))
}

pub fn describe_link_state(locale: Locale, state: LinkState) -> (String, StatusTone) {
    match state {
        LinkState::Off => (I18N.t_in(locale, "int-status-off"), StatusTone::Neutral),
        LinkState::Connecting => (
            I18N.t_in(locale, "int-status-connecting"),
            StatusTone::Warning,
        ),
        LinkState::Connected(text) => (text, StatusTone::Success),
        LinkState::NeedsAuth => (
            I18N.t_in(locale, "int-status-needs-token"),
            StatusTone::Warning,
        ),
        LinkState::Error(text) => (text, StatusTone::Danger),
    }
}

/// A dot-and-text badge backed by any reactive [`LinkState`] reader.
pub fn state_badge(
    ui: Ui,
    read: impl Fn() -> LinkState + Send + Sync + Clone + 'static,
) -> AnyView {
    let read_conn = read.clone();
    let describe = move || describe_link_state(ui.chrome.locale.get(), read());
    breathing_badge(ui, describe, move || read_conn() == LinkState::Connecting)
}

/// The Bilibili switch's badge: whichever source carries its chat.
pub fn bilibili_badge(ui: Ui) -> AnyView {
    let get = move || {
        use nanatype_settings::{BilibiliLink, BilibiliSource};
        let b = ui.chrome.settings.with(|s| s.integrations.bilibili.clone());
        let no_link = b.enabled && b.source == BilibiliSource::Link;
        ui.chat.source.with(|cs| {
            let slot = match (&b.source, b.link) {
                (BilibiliSource::Comet, _) => cs.get(BliveFeedKind::Comet),
                (_, BilibiliLink::Laplace) => cs.get(BliveFeedKind::Laplace),
                (_, BilibiliLink::Blivechat) => cs.get(BliveFeedKind::Blivechat),
            };
            (slot.text.clone(), slot.link, no_link)
        })
    };
    let describe = move || {
        let locale = ui.chrome.locale.get();
        let (line, link, enabled_link) = get();
        let unconfigured = enabled_link
            && link == crate::ui::danmaku::Link::Off
            && (line.is_empty()
                || line == I18N.t_in(locale, "int-status-off")
                || line == I18N.t_in(locale, "chat-status-no-room"));
        let text = if unconfigured {
            I18N.t_in(locale, "chat-status-no-room")
        } else if line.is_empty() {
            I18N.t_in(locale, "int-status-off")
        } else {
            line
        };
        let tone = if unconfigured {
            StatusTone::Warning
        } else {
            link.tone().status()
        };
        (text, tone)
    };
    breathing_badge(ui, describe, move || {
        get().1 == crate::ui::danmaku::Link::Connecting
    })
}

/// The other platforms' badge: the 彗星号 connection while they are read.
pub fn comet_badge(ui: Ui) -> AnyView {
    chat_badge(ui, move || {
        if ui
            .chrome
            .settings
            .with(|s| s.integrations.comet.other_platforms)
        {
            ui.chat.source.with(|cs| {
                let slot = cs.get(BliveFeedKind::Comet);
                (slot.text.clone(), slot.link)
            })
        } else {
            (String::new(), crate::ui::danmaku::Link::Off)
        }
    })
}

fn chat_badge(
    ui: Ui,
    get: impl Fn() -> (String, crate::ui::danmaku::Link) + Send + Sync + Copy + 'static,
) -> AnyView {
    use crate::ui::danmaku::Link;
    let describe = move || {
        let locale = ui.chrome.locale.get();
        let (line, link) = get();
        let text = if line.is_empty() {
            I18N.t_in(locale, "int-status-off")
        } else {
            line
        };
        (text, link.tone().status())
    };
    breathing_badge(ui, describe, move || get().1 == Link::Connecting)
}

fn breathing_badge(
    ui: Ui,
    describe: impl Fn() -> (String, StatusTone) + Send + Sync + Clone + 'static,
    connecting: impl Fn() -> bool + Send + Sync + 'static,
) -> AnyView {
    let (text, tone) = describe();
    let describe_bind = describe.clone();
    let badge =
        widget(StatusBadge::new(text, tone).compact(true)).bind(move |b: &mut StatusBadge| {
            let (text, tone) = describe_bind();
            let text: Arc<str> = text.into();
            if b.label != text {
                b.label = text;
            }
            b.tone = tone;
        });
    widget(Stack::row(0.0).with_layout(|l| l.flex_shrink = Some(0.0)))
        .visible(move || describe().1 != StatusTone::Neutral)
        .bind(move |s: &mut Stack| {
            let connecting = connecting();
            let opacity = if connecting && !ui.chrome.reduced_motion.get() {
                let phase = (ui.settings_ui.pulse_ms.get() % PULSE_MS) as f32 / PULSE_MS as f32;
                let wave = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
                0.55 + 0.45 * wave
            } else {
                1.0
            };
            crate::ui::restyle(s, |l| l.opacity = Some(opacity));
        })
        .children(badge)
        .into_any()
}
