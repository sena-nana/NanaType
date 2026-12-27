//! Single shared catalog of editor markers, markup tags, icons, and labels
//! used across the control palette, cheat sheet, and completion popup.

use nana_ui::icons_tabler as ti;
use nana_ui::runtime::Icon;
use nanatype_model::{ContinuousKind, EntranceKind, Inline, Marker, Pace};

use crate::completion::Trigger;
use crate::msg::Tool;
use crate::ui::rich::ChipKind;

#[derive(Clone, Copy)]
pub(super) struct CheatMarkerSpec {
    pub kind: ChipKind,
    pub icon: Icon,
    pub markup: &'static str,
    pub meaning_key: &'static str,
}

pub(super) const CHEAT_MARKERS: [CheatMarkerSpec; 7] = [
    CheatMarkerSpec {
        kind: ChipKind::Wait,
        icon: ti::CLOCK,
        markup: "/wait 500",
        meaning_key: "cheat-wait",
    },
    CheatMarkerSpec {
        kind: ChipKind::Continue,
        icon: ti::PLAYER_PLAY,
        markup: "/pause",
        meaning_key: "cheat-pause",
    },
    CheatMarkerSpec {
        kind: ChipKind::Page,
        icon: ti::PAGE_BREAK,
        markup: "/page",
        meaning_key: "cheat-page",
    },
    CheatMarkerSpec {
        kind: ChipKind::Expression,
        icon: ti::MOOD_SMILE,
        markup: "/expr …",
        meaning_key: "cheat-expr",
    },
    CheatMarkerSpec {
        kind: ChipKind::Sound,
        icon: ti::MUSIC,
        markup: "/se …",
        meaning_key: "cheat-se",
    },
    CheatMarkerSpec {
        kind: ChipKind::Picture,
        icon: ti::STICKER,
        markup: "[sticker=…]",
        meaning_key: "cheat-sticker",
    },
    CheatMarkerSpec {
        kind: ChipKind::Mention,
        icon: ti::AT,
        markup: "@…",
        meaning_key: "cheat-at",
    },
];

pub(super) const WAIT_PRESETS_MS: [u32; 3] = [250, 500, 1000];

#[derive(Clone, Copy)]
pub(super) struct MarkerControlSpec {
    pub kind: ChipKind,
    pub icon: Icon,
    pub label_key: &'static str,
    pub markup: &'static str,
    pub meaning_key: &'static str,
    pub marker: fn() -> Marker,
}

pub(super) const RHYTHM_MARKERS: [MarkerControlSpec; 3] = [
    MarkerControlSpec {
        kind: ChipKind::Continue,
        icon: ti::PLAYER_PLAY,
        label_key: "tb-pause",
        markup: "[pause]",
        meaning_key: "cheat-pause",
        marker: || Marker::Pause { auto_ms: None },
    },
    MarkerControlSpec {
        kind: ChipKind::Continue,
        icon: ti::PLAYER_PLAY,
        label_key: "tb-pause-auto",
        markup: "[pause auto=1500]",
        meaning_key: "tb-pause-auto",
        marker: || Marker::Pause {
            auto_ms: Some(1500),
        },
    },
    MarkerControlSpec {
        kind: ChipKind::Page,
        icon: ti::PAGE_BREAK,
        label_key: "tb-page",
        markup: "[page]",
        meaning_key: "cheat-page",
        marker: || Marker::Page,
    },
];

#[derive(Clone, Copy)]
pub(super) struct WrapTagSpec {
    pub icon: Icon,
    pub label_key: &'static str,
    pub tag: &'static str,
    pub kind: WrapTagKind,
}

#[derive(Clone, Copy)]
pub(super) enum WrapTagKind {
    Continuous(ContinuousKind),
    Emphasis,
    Entrance(EntranceKind),
}

pub(super) const EFFECT_TAGS: [WrapTagSpec; 7] = [
    WrapTagSpec {
        icon: ti::ACTIVITY,
        label_key: "tb-effect-shake",
        tag: "shake",
        kind: WrapTagKind::Continuous(ContinuousKind::Shake),
    },
    WrapTagSpec {
        icon: ti::WAVE_SINE,
        label_key: "tb-effect-wave",
        tag: "wave",
        kind: WrapTagKind::Continuous(ContinuousKind::Wave),
    },
    WrapTagSpec {
        icon: ti::ARROW_BOUNCE,
        label_key: "tb-effect-jump",
        tag: "jump",
        kind: WrapTagKind::Continuous(ContinuousKind::Jump),
    },
    WrapTagSpec {
        icon: ti::RAINBOW,
        label_key: "tb-effect-rainbow",
        tag: "rainbow",
        kind: WrapTagKind::Continuous(ContinuousKind::Rainbow),
    },
    WrapTagSpec {
        icon: ti::HEARTBEAT,
        label_key: "tb-effect-pulse",
        tag: "pulse",
        kind: WrapTagKind::Continuous(ContinuousKind::Pulse),
    },
    WrapTagSpec {
        icon: ti::BULB_OFF,
        label_key: "tb-effect-flicker",
        tag: "flicker",
        kind: WrapTagKind::Continuous(ContinuousKind::Flicker),
    },
    WrapTagSpec {
        icon: ti::BOLD,
        label_key: "tb-emphasis",
        tag: "em",
        kind: WrapTagKind::Emphasis,
    },
];

pub(super) const ENTRANCE_TAGS: [WrapTagSpec; 3] = [
    WrapTagSpec {
        icon: ti::BLUR,
        label_key: "tb-entrance-fade",
        tag: "fade",
        kind: WrapTagKind::Entrance(EntranceKind::Fade),
    },
    WrapTagSpec {
        icon: ti::ZOOM_IN,
        label_key: "tb-entrance-pop",
        tag: "pop",
        kind: WrapTagKind::Entrance(EntranceKind::Pop),
    },
    WrapTagSpec {
        icon: ti::ARROW_UP,
        label_key: "tb-entrance-slide",
        tag: "slide",
        kind: WrapTagKind::Entrance(EntranceKind::SlideUp),
    },
];

#[derive(Clone, Copy)]
pub(super) struct PaceSpec {
    pub icon: Icon,
    pub label_key: &'static str,
    pub markup: &'static str,
    pub pace: Pace,
}

pub(super) const PACE_TAGS: [PaceSpec; 4] = [
    PaceSpec {
        icon: ti::WALK,
        label_key: "tb-speed-slow",
        markup: "[speed=2]…[/speed]",
        pace: Pace::Scale(2.0),
    },
    PaceSpec {
        icon: ti::RUN,
        label_key: "tb-speed-fast",
        markup: "[speed=0.5]…[/speed]",
        pace: Pace::Scale(0.5),
    },
    PaceSpec {
        icon: ti::BOLT,
        label_key: "tb-speed-instant",
        markup: "[instant]…[/instant]",
        pace: Pace::Instant,
    },
    PaceSpec {
        icon: ti::REFRESH,
        label_key: "tb-speed-reset",
        markup: "",
        pace: Pace::Inherit,
    },
];

pub(super) fn trigger_icon(trigger: Option<Trigger>) -> Icon {
    match trigger {
        Some(Trigger::Mention) => ti::AT,
        Some(Trigger::Phrase) => ti::QUOTE,
        _ => ti::SLASH,
    }
}

pub(super) fn marker_tool(marker: Marker) -> Tool {
    Tool::Insert(Inline::Marker(marker))
}
