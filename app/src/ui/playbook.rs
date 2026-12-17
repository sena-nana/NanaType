//! Scenario-based Playbook (`玩法指南`) views: an in-workbench scrollable
//! overlay panel and a Settings page card grid.

use std::sync::Arc;

use nana_ui::ButtonKind;
use nana_ui::icons_tabler as ti;
use nana_ui::runtime::view::{AnyView, IntoView, dynamic, widget};
use nana_ui::runtime::{
    Activate, Button, Dialog, DialogCloseRequested, Icon, IconButton, IconGlyph, ScrollAxes,
    ScrollView, Stack, Text,
};
use nana_ui_core::{AlignSpec, ControlSize, DialogSize, LengthSpec, SemanticColorRole};
use nanatype_core::Cmd;
use nanatype_settings::InputMode;

use super::{I18N, InputPopupPanel, Ui};
use crate::msg::{ChatMsg, GlobalAction, Msg, ScriptMsg, SpeechMsg, WindowMsg};
use crate::ui::kit::{self, Tone, Type, gap, icon, inset};
use crate::windows::AppWindow;

const PLAYBOOK_CARD_MIN_W: f32 = 280.0;
const FALLBACK_EFFECTS_SAMPLE: &str = "[wave]大家好！[/wave][wait=400][shake]哇～[/shake]";

#[derive(Clone, Copy)]
enum SettingsTarget {
    Assets,
    Platforms,
    Voice,
    Integrations,
    Profiles,
}

/// Isolated Settings target mapping so Wave 2B page consolidation routes directly.
fn settings_target(target: SettingsTarget) -> WindowMsg {
    use crate::ui::settings::{AssetsVoiceTab, DanmakuHistoryTab, SettingsRoute, StreamExtendTab};
    let route = match target {
        SettingsTarget::Assets => SettingsRoute::AssetsVoice(AssetsVoiceTab::Assets),
        SettingsTarget::Platforms => SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms),
        SettingsTarget::Voice => SettingsRoute::AssetsVoice(AssetsVoiceTab::Voice),
        SettingsTarget::Integrations => SettingsRoute::StreamExtend(StreamExtendTab::Integrations),
        SettingsTarget::Profiles => SettingsRoute::RolesProfiles,
    };
    WindowMsg::SettingsTarget {
        route,
        advanced: false,
    }
}

#[derive(Clone, Copy)]
enum CardActionKind {
    OpenStickersDrawer,
    OpenAssetsSettings,
    PlayEffectsSample,
    OpenEffectsDrawer,
    OpenChatWindow,
    OpenPlatformsSettings,
    ToggleSpeech,
    OpenVoiceSettings,
    OpenScriptWindow,
    OpenScriptImport,
    OpenIntegrationsSettings,
    TriggerQuickInput,
    OpenProfilesSettings,
}

#[derive(Clone, Copy)]
struct ActionSpec {
    key: &'static str,
    label_key: &'static str,
    primary: bool,
    kind: CardActionKind,
}

#[derive(Clone, Copy)]
struct CardSpec {
    key: &'static str,
    icon: Icon,
    title_key: &'static str,
    steps: [&'static str; 3],
    actions: &'static [ActionSpec],
}

const CARDS: [CardSpec; 7] = [
    CardSpec {
        key: "playbook-card-stickers",
        icon: ti::STICKER,
        title_key: "playbook-stickers-title",
        steps: [
            "playbook-stickers-step-1",
            "playbook-stickers-step-2",
            "playbook-stickers-step-3",
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-stickers-drawer",
                label_key: "playbook-stickers-action",
                primary: true,
                kind: CardActionKind::OpenStickersDrawer,
            },
            ActionSpec {
                key: "playbook-action-stickers-settings",
                label_key: "playbook-open-assets",
                primary: false,
                kind: CardActionKind::OpenAssetsSettings,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-effects",
        icon: ti::SPARKLES,
        title_key: "playbook-effects-title",
        steps: [
            "playbook-effects-step-1",
            "playbook-effects-step-2",
            "playbook-effects-step-3",
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-effects-sample",
                label_key: "playbook-effects-action",
                primary: true,
                kind: CardActionKind::PlayEffectsSample,
            },
            ActionSpec {
                key: "playbook-action-effects-drawer",
                label_key: "playbook-effects-drawer",
                primary: false,
                kind: CardActionKind::OpenEffectsDrawer,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-danmaku",
        icon: ti::MESSAGES,
        title_key: "playbook-danmaku-title",
        steps: [
            "playbook-danmaku-step-1",
            "playbook-danmaku-step-2",
            "playbook-danmaku-step-3",
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-danmaku-window",
                label_key: "playbook-danmaku-action",
                primary: true,
                kind: CardActionKind::OpenChatWindow,
            },
            ActionSpec {
                key: "playbook-action-danmaku-settings",
                label_key: "playbook-open-platforms",
                primary: false,
                kind: CardActionKind::OpenPlatformsSettings,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-voice",
        icon: ti::MICROPHONE,
        title_key: "playbook-voice-title",
        steps: [
            "playbook-voice-step-1",
            "playbook-voice-step-2",
            "playbook-voice-step-3",
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-voice-toggle",
                label_key: "playbook-voice-action",
                primary: true,
                kind: CardActionKind::ToggleSpeech,
            },
            ActionSpec {
                key: "playbook-action-voice-settings",
                label_key: "playbook-open-voice",
                primary: false,
                kind: CardActionKind::OpenVoiceSettings,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-script",
        icon: ti::FILE_TEXT,
        title_key: "playbook-script-title",
        steps: [
            "playbook-script-step-1",
            "playbook-script-step-2",
            "playbook-script-step-3",
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-script-window",
                label_key: "playbook-script-action",
                primary: true,
                kind: CardActionKind::OpenScriptWindow,
            },
            ActionSpec {
                key: "playbook-action-script-import",
                label_key: "playbook-script-import",
                primary: false,
                kind: CardActionKind::OpenScriptImport,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-avatar",
        icon: ti::LINK,
        title_key: "playbook-avatar-title",
        steps: [
            "playbook-avatar-step-1",
            "playbook-avatar-step-2",
            "playbook-avatar-step-3",
        ],
        actions: &[ActionSpec {
            key: "playbook-action-avatar-settings",
            label_key: "playbook-avatar-action",
            primary: true,
            kind: CardActionKind::OpenIntegrationsSettings,
        }],
    },
    CardSpec {
        key: "playbook-card-profiles",
        icon: ti::BOLT,
        title_key: "playbook-profiles-title",
        steps: [
            "playbook-profiles-step-1",
            "playbook-profiles-step-2",
            "playbook-profiles-step-3",
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-quick-summon",
                label_key: "playbook-profiles-action",
                primary: true,
                kind: CardActionKind::TriggerQuickInput,
            },
            ActionSpec {
                key: "playbook-action-profiles-settings",
                label_key: "playbook-open-profiles",
                primary: false,
                kind: CardActionKind::OpenProfilesSettings,
            },
        ],
    },
];

fn overlay_cards_body(ui: Ui) -> AnyView {
    let cards: Vec<AnyView> = CARDS
        .iter()
        .map(|spec| scenario_card(ui, *spec, true))
        .collect();

    widget(ScrollView::new(ScrollAxes::Vertical).with_layout(|l| {
        l.width = Some(LengthSpec::Fill);
        l.height = Some(LengthSpec::Px(0.0));
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
    }))
    .key("playbook-overlay-scroll")
    .children(
        widget(
            Stack::column(0.0)
                .gap_step(gap::step::GROUP)
                .padding_step(inset::step::PANEL, inset::step::PANEL)
                .width(LengthSpec::Fill),
        )
        .children((Type::Caption.view(ui.now_t("playbook-subtitle")), cards)),
    )
    .into_any()
}

/// Playbook modal [`Dialog`] inside the Input Workbench's [`OverlayHost`].
pub fn overlay_dialog(ui: Ui) -> AnyView {
    let body = widget(Stack::fill_column(0.0).with_layout(|l| {
        l.min_width = Some(LengthSpec::Px(0.0));
        l.min_height = Some(LengthSpec::Px(0.0));
    }))
    .children(dynamic(
        move || ui.chrome.locale.get(),
        move |_| overlay_cards_body(ui),
    ));

    let close = widget(
        IconButton::new(ti::X, ui.now_t("playbook-close"))
            .kind(ButtonKind::Ghost)
            .size(ControlSize::Small)
            .with_tooltip(ui.now_t("playbook-close")),
    )
    .key("playbook-close")
    .bind(move |b: &mut IconButton| {
        let label: Arc<str> = ui.now_t("playbook-close").into();
        if b.label != label {
            b.label = Arc::clone(&label);
        }
        if let Some(tip) = b.tooltip.as_mut()
            && tip.label != label
        {
            tip.label = label;
        }
    })
    .on_cx(move |_, _: &Activate, cx| {
        InputPopupPanel::None.show(cx);
    });

    widget(Dialog::new(ui.now_t("playbook-title")).size(DialogSize::capped(540.0, 88.0)))
        .key("playbook-overlay-panel")
        .title_icon(widget(
            IconGlyph::new(ti::COMPASS)
                .size(icon::MD)
                .role(SemanticColorRole::Accent)
                .decorative(),
        ))
        .close_action(close)
        .body(body)
        .bind(move |d: &mut Dialog| {
            let title: Arc<str> = ui.now_t("playbook-title").into();
            if d.title != title {
                d.title = title;
            }
        })
        .open(move || {
            !ui.input.close_prompt_open.get()
                && crate::ui::effective_input_popup(ui) == InputPopupPanel::Playbook
        })
        .on_cx(move |_, _: &DialogCloseRequested, cx| {
            if ui.input.popup.get_untracked() == InputPopupPanel::Playbook {
                InputPopupPanel::None.show(cx);
            }
        })
        .into_any()
}

/// Playbook overlay panel inside the Input Workbench (standalone view for tests).
pub fn overlay_panel(ui: Ui) -> AnyView {
    dynamic(
        move || ui.chrome.locale.get(),
        move |_| {
            let header = widget(
                Stack::bar(0.0)
                    .gap_step(gap::step::CONTROL)
                    .padding_step(inset::step::BAR_X, inset::step::BAR_Y)
                    .surface(SemanticColorRole::Surface)
                    .align(AlignSpec::Center)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.flex_shrink = Some(0.0)),
            )
            .children((
                widget(
                    IconGlyph::new(ti::COMPASS)
                        .size(icon::MD)
                        .role(SemanticColorRole::Accent)
                        .decorative(),
                ),
                widget(Text::new(ui.now_t("playbook-title")).style(Type::Title.one_line())),
                kit::spacer(),
                widget(
                    IconButton::new(ti::X, ui.now_t("playbook-close"))
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .with_tooltip(ui.now_t("playbook-close")),
                )
                .key("playbook-close")
                .on_cx(move |_, _: &Activate, cx| {
                    InputPopupPanel::None.show(cx);
                }),
            ));

            let body = overlay_cards_body(ui);

            widget(
                Stack::fill_column(0.0)
                    .surface(SemanticColorRole::Background)
                    .with_layout(|l| {
                        l.min_width = Some(LengthSpec::Px(0.0));
                        l.min_height = Some(LengthSpec::Px(0.0));
                    }),
            )
            .key("playbook-overlay-panel")
            .children((header, kit::rule(), body))
            .into_any()
        },
    )
    .into_any()
}

/// Playbook section/view inside the Settings window.
pub fn settings_view(ui: Ui) -> AnyView {
    dynamic(
        move || ui.chrome.locale.get(),
        move |_| {
            let cards: Vec<AnyView> = CARDS
                .iter()
                .map(|spec| scenario_card(ui, *spec, false))
                .collect();
            widget(
                Stack::column(0.0)
                    .gap_step(gap::step::GROUP)
                    .width(LengthSpec::Fill),
            )
            .key("playbook-settings-view")
            .children((
                Type::Lead.view(ui.now_t("playbook-subtitle")),
                widget(
                    Stack::row(0.0)
                        .gap_step(gap::step::GROUP)
                        .align(AlignSpec::Stretch)
                        .wrap(true)
                        .width(LengthSpec::Fill)
                        .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::GROUP))),
                )
                .children(cards),
            ))
            .into_any()
        },
    )
    .into_any()
}

fn scenario_card(ui: Ui, spec: CardSpec, in_overlay: bool) -> AnyView {
    let header = widget(
        Stack::row(0.0)
            .gap_step(gap::step::CONTROL)
            .align(AlignSpec::Center)
            .width(LengthSpec::Fill),
    )
    .children((
        kit::icon_tile(spec.icon, icon::LG, Tone::Accent),
        widget(Text::new(ui.now_t(spec.title_key)).style({
            let mut st = Type::Strong.style();
            let l = Arc::make_mut(&mut st.layout);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            st
        })),
    ));

    let steps: Vec<AnyView> = spec
        .steps
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let mut style = Type::Caption.style();
            Arc::make_mut(&mut style.layout).min_width = Some(LengthSpec::Px(0.0));
            widget(
                Text::new(format!("{}. {}", i + 1, ui.now_t(key)))
                    .style(style)
                    .color(SemanticColorRole::Muted),
            )
            .into_any()
        })
        .collect();

    let buttons: Vec<AnyView> = spec
        .actions
        .iter()
        .map(|action| {
            let kind = action.kind;
            let button_kind = if action.primary {
                ButtonKind::Subtle
            } else {
                ButtonKind::Ghost
            };
            let btn = widget(
                Button::new(ui.now_t(action.label_key))
                    .kind(button_kind)
                    .size(ControlSize::Small),
            )
            .key(action.key)
            .on_cx(move |_, _: &Activate, cx| {
                dispatch_card_action(ui, kind, in_overlay, cx);
            });
            if matches!(kind, CardActionKind::TriggerQuickInput) {
                btn.bind(move |b: &mut Button| {
                    let _ = ui.chrome.locale.get();
                    let label =
                        ui.chrome
                            .settings
                            .with(|s| match GlobalAction::QuickInput.get(s) {
                                Some(hk) => ui.tr(
                                    "playbook-profiles-action-key",
                                    &[("key", hk.label(crate::ui::META_LABEL).into())],
                                ),
                                None => ui.now_t("playbook-profiles-action"),
                            });
                    if b.label != label {
                        b.label = label;
                    }
                })
                .into_any()
            } else {
                btn.into_any()
            }
        })
        .collect();

    let mut card = kit::panel();
    if in_overlay {
        card = card.width(LengthSpec::Fill);
    } else {
        card = card
            .width(LengthSpec::Px(PLAYBOOK_CARD_MIN_W))
            .grow(1.0)
            .shrink(1.0)
            .with_layout(|l| {
                l.min_width = Some(LengthSpec::Px(PLAYBOOK_CARD_MIN_W));
                l.max_width = Some(LengthSpec::Percent(100.0));
            });
    }

    widget(card)
        .key(spec.key)
        .children((
            header,
            widget(Stack::column(0.0).gap_step(gap::step::TIGHT)).children(steps),
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .wrap(true)
                    .width(LengthSpec::Fill)
                    .with_layout(|l| l.row_gap = Some(LengthSpec::Px(gap::TIGHT))),
            )
            .children(buttons),
        ))
        .into_any()
}

fn dispatch_card_action(
    ui: Ui,
    kind: CardActionKind,
    in_overlay: bool,
    cx: &mut nana_ui::runtime::ViewContext<'_, Button>,
) {
    let mut close_overlay = || {
        if in_overlay {
            InputPopupPanel::None.show(cx);
        }
    };
    match kind {
        CardActionKind::OpenStickersDrawer => {
            close_overlay();
            InputPopupPanel::Stickers.show(cx);
            if !in_overlay {
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Input)));
            }
        }
        CardActionKind::OpenAssetsSettings => {
            close_overlay();
            cx.dispatch_program_all(Msg::Window(settings_target(SettingsTarget::Assets)));
        }
        CardActionKind::PlayEffectsSample => {
            close_overlay();
            let line = if I18N.has("playbook-effects-sample-line") {
                ui.now_t("playbook-effects-sample-line")
            } else {
                FALLBACK_EFFECTS_SAMPLE.to_owned()
            };
            if !in_overlay
                && ui
                    .chrome
                    .settings
                    .with_untracked(|s| !s.overlays.display.visible && !s.output.display.enabled)
            {
                cx.dispatch_program_all(Msg::Notice {
                    text: ui.now_t("wb-no-output-hint"),
                    error: false,
                    source: crate::msg::NoticeSource::App,
                });
            }
            cx.dispatch_program_all(Msg::Core(Cmd::SendMarkup(line)));
        }
        CardActionKind::OpenEffectsDrawer => {
            close_overlay();
            InputPopupPanel::Effects.show(cx);
            if !in_overlay {
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Input)));
            }
        }
        CardActionKind::OpenChatWindow => {
            close_overlay();
            cx.dispatch_program_all(Msg::Chat(ChatMsg::Show));
            if !in_overlay {
                cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Input)));
            }
        }
        CardActionKind::OpenPlatformsSettings => {
            close_overlay();
            cx.dispatch_program_all(Msg::Window(settings_target(SettingsTarget::Platforms)));
        }
        CardActionKind::ToggleSpeech => {
            close_overlay();
            cx.dispatch_program_all(Msg::Speech(SpeechMsg::Toggle));
        }
        CardActionKind::OpenVoiceSettings => {
            close_overlay();
            cx.dispatch_program_all(Msg::Window(settings_target(SettingsTarget::Voice)));
        }
        CardActionKind::OpenScriptWindow => {
            close_overlay();
            cx.dispatch_program_all(Msg::Settings(crate::msg::SettingsMsg::SetInputMode(
                InputMode::Script,
            )));
            cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Script)));
        }
        CardActionKind::OpenScriptImport => {
            close_overlay();
            cx.dispatch_program_all(Msg::Settings(crate::msg::SettingsMsg::SetInputMode(
                InputMode::Script,
            )));
            cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Script)));
            cx.dispatch_program_all(Msg::Script(ScriptMsg::OpenImport { edit: false }));
        }
        CardActionKind::OpenIntegrationsSettings => {
            close_overlay();
            cx.dispatch_program_all(Msg::Window(settings_target(SettingsTarget::Integrations)));
        }
        CardActionKind::TriggerQuickInput => {
            close_overlay();
            cx.dispatch_program_all(Msg::Hotkey(GlobalAction::QuickInput));
        }
        CardActionKind::OpenProfilesSettings => {
            close_overlay();
            cx.dispatch_program_all(Msg::Window(settings_target(SettingsTarget::Profiles)));
        }
    }
}
