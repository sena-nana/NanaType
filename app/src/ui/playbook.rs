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
use nana_ui_core::{
    AlignSpec, BackgroundImage, BackgroundImageFit, BackgroundPosition, BackgroundRepeat,
    ControlSize, DialogSize, LengthSpec, RadiusTier, SemanticColorRole,
};
use nanatype_core::Cmd;

use super::{I18N, InputPopupPanel, Ui};
use crate::msg::{ChatMsg, GlobalAction, Msg, ScriptMsg, SpeechMsg, WindowMsg};
use crate::ui::kit::theme::Chrome;
use crate::ui::kit::{self, Tone, Type, gap, icon, inset};
use crate::windows::AppWindow;

mod art;

const PLAYBOOK_CARD_MIN_W: f32 = 320.0;
/// Height of a step's diagram tile; its width is a third of the card.
const STEP_ART_H: f32 = 60.0;
const FALLBACK_EFFECTS_SAMPLE: &str = "[wave]大家好！[/wave][wait=400][shake]哇～[/shake]";

#[derive(Clone, Copy)]
enum SettingsTarget {
    Stickers,
    Platforms,
    Voice,
    Integrations,
    Profiles,
}

/// Isolated Settings target mapping so Wave 2B page consolidation routes directly.
fn settings_target(target: SettingsTarget) -> WindowMsg {
    use crate::ui::settings::{AssetsVoiceTab, DanmakuHistoryTab, SettingsRoute, StreamExtendTab};
    let route = match target {
        SettingsTarget::Stickers => SettingsRoute::AssetsVoice(AssetsVoiceTab::Stickers),
        SettingsTarget::Platforms => SettingsRoute::DanmakuHistory(DanmakuHistoryTab::Platforms),
        SettingsTarget::Voice => SettingsRoute::AssetsVoice(AssetsVoiceTab::Voice),
        SettingsTarget::Integrations => SettingsRoute::StreamExtend(StreamExtendTab::Integrations),
        SettingsTarget::Profiles => SettingsRoute::Characters,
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
    /// `None`: the card's one text button. `Some`: an icon button whose
    /// label is its tooltip.
    icon: Option<Icon>,
    kind: CardActionKind,
}

/// One step of a scenario: a small diagram over a few words.
#[derive(Clone, Copy)]
struct StepSpec {
    caption_key: &'static str,
    art: art::Art,
}

#[derive(Clone, Copy)]
struct CardSpec {
    key: &'static str,
    icon: Icon,
    title_key: &'static str,
    steps: [StepSpec; 3],
    actions: &'static [ActionSpec],
}

const CARDS: [CardSpec; 7] = [
    CardSpec {
        key: "playbook-card-stickers",
        icon: ti::STICKER,
        title_key: "playbook-stickers-title",
        steps: [
            StepSpec {
                caption_key: "playbook-stickers-step-1",
                art: art::stickers_open,
            },
            StepSpec {
                caption_key: "playbook-stickers-step-2",
                art: art::stickers_formats,
            },
            StepSpec {
                caption_key: "playbook-stickers-step-3",
                art: art::stickers_insert,
            },
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-stickers-drawer",
                label_key: "playbook-stickers-action",
                icon: None,
                kind: CardActionKind::OpenStickersDrawer,
            },
            ActionSpec {
                key: "playbook-action-stickers-settings",
                label_key: "playbook-open-assets",
                icon: Some(ti::SETTINGS),
                kind: CardActionKind::OpenAssetsSettings,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-effects",
        icon: ti::SPARKLES,
        title_key: "playbook-effects-title",
        steps: [
            StepSpec {
                caption_key: "playbook-effects-step-1",
                art: art::effects_select,
            },
            StepSpec {
                caption_key: "playbook-effects-step-2",
                art: art::effects_pause,
            },
            StepSpec {
                caption_key: "playbook-effects-step-3",
                art: art::effects_slash,
            },
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-effects-sample",
                label_key: "playbook-effects-action",
                icon: None,
                kind: CardActionKind::PlayEffectsSample,
            },
            ActionSpec {
                key: "playbook-action-effects-drawer",
                label_key: "playbook-effects-drawer",
                icon: Some(ti::WAND),
                kind: CardActionKind::OpenEffectsDrawer,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-danmaku",
        icon: ti::MESSAGES,
        title_key: "playbook-danmaku-title",
        steps: [
            StepSpec {
                caption_key: "playbook-danmaku-step-1",
                art: art::danmaku_connect,
            },
            StepSpec {
                caption_key: "playbook-danmaku-step-2",
                art: art::danmaku_feed,
            },
            StepSpec {
                caption_key: "playbook-danmaku-step-3",
                art: art::danmaku_reply,
            },
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-danmaku-window",
                label_key: "playbook-danmaku-action",
                icon: None,
                kind: CardActionKind::OpenChatWindow,
            },
            ActionSpec {
                key: "playbook-action-danmaku-settings",
                label_key: "playbook-open-platforms",
                icon: Some(ti::SETTINGS),
                kind: CardActionKind::OpenPlatformsSettings,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-voice",
        icon: ti::MICROPHONE,
        title_key: "playbook-voice-title",
        steps: [
            StepSpec {
                caption_key: "playbook-voice-step-1",
                art: art::voice_mic,
            },
            StepSpec {
                caption_key: "playbook-voice-step-2",
                art: art::voice_autosend,
            },
            StepSpec {
                caption_key: "playbook-voice-step-3",
                art: art::voice_tts,
            },
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-voice-toggle",
                label_key: "playbook-voice-action",
                icon: None,
                kind: CardActionKind::ToggleSpeech,
            },
            ActionSpec {
                key: "playbook-action-voice-settings",
                label_key: "playbook-open-voice",
                icon: Some(ti::SETTINGS),
                kind: CardActionKind::OpenVoiceSettings,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-script",
        icon: ti::FILE_TEXT,
        title_key: "playbook-script-title",
        steps: [
            StepSpec {
                caption_key: "playbook-script-step-1",
                art: art::script_import,
            },
            StepSpec {
                caption_key: "playbook-script-step-2",
                art: art::script_enter,
            },
            StepSpec {
                caption_key: "playbook-script-step-3",
                art: art::script_jump,
            },
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-script-window",
                label_key: "playbook-script-action",
                icon: None,
                kind: CardActionKind::OpenScriptWindow,
            },
            ActionSpec {
                key: "playbook-action-script-import",
                label_key: "playbook-script-import",
                icon: Some(ti::FILE_IMPORT),
                kind: CardActionKind::OpenScriptImport,
            },
        ],
    },
    CardSpec {
        key: "playbook-card-avatar",
        icon: ti::LINK,
        title_key: "playbook-avatar-title",
        steps: [
            StepSpec {
                caption_key: "playbook-avatar-step-1",
                art: art::avatar_link,
            },
            StepSpec {
                caption_key: "playbook-avatar-step-2",
                art: art::avatar_lipsync,
            },
            StepSpec {
                caption_key: "playbook-avatar-step-3",
                art: art::avatar_expr,
            },
        ],
        actions: &[ActionSpec {
            key: "playbook-action-avatar-settings",
            label_key: "playbook-avatar-action",
            icon: None,
            kind: CardActionKind::OpenIntegrationsSettings,
        }],
    },
    CardSpec {
        key: "playbook-card-profiles",
        icon: ti::BOLT,
        title_key: "playbook-profiles-title",
        steps: [
            StepSpec {
                caption_key: "playbook-profiles-step-1",
                art: art::profiles_save,
            },
            StepSpec {
                caption_key: "playbook-profiles-step-2",
                art: art::profiles_summon,
            },
            StepSpec {
                caption_key: "playbook-profiles-step-3",
                art: art::profiles_autohide,
            },
        ],
        actions: &[
            ActionSpec {
                key: "playbook-action-quick-summon",
                label_key: "playbook-profiles-action",
                icon: None,
                kind: CardActionKind::TriggerQuickInput,
            },
            ActionSpec {
                key: "playbook-action-profiles-settings",
                label_key: "playbook-open-profiles",
                icon: Some(ti::SETTINGS),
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
    // Every card's actions take one shape: icon buttons (settings, import…)
    // named by tooltip, then a short text button that starts the feature,
    // flush with the card's right edge so the text buttons line up.
    let mut ordered = spec.actions.to_vec();
    ordered.sort_by_key(|a| a.icon.is_none());
    let actions: Vec<AnyView> = ordered
        .iter()
        .map(|action| {
            let kind = action.kind;
            let label = ui.now_t(action.label_key);
            match action.icon {
                None => widget(
                    Button::new(label)
                        .kind(ButtonKind::Subtle)
                        .size(ControlSize::Small),
                )
                .key(action.key)
                .on_cx(move |_, _: &Activate, cx| {
                    dispatch_card_action(ui, kind, in_overlay, cx);
                })
                .into_any(),
                Some(glyph) => widget(
                    IconButton::new(glyph, label.clone())
                        .kind(ButtonKind::Ghost)
                        .size(ControlSize::Small)
                        .with_tooltip(label),
                )
                .key(action.key)
                .on_cx(move |_, _: &Activate, cx| {
                    dispatch_card_action(ui, kind, in_overlay, cx);
                })
                .into_any(),
            }
        })
        .collect();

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
            l.flex_grow = Some(1.0);
            l.flex_shrink = Some(1.0);
            l.min_width = Some(LengthSpec::Px(0.0));
            st
        })),
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Center)
                .with_layout(|l| l.flex_shrink = Some(0.0)),
        )
        .key(format!("{}-actions", spec.key))
        .children(actions),
    ));

    let steps: Vec<AnyView> = spec
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| step_tile(ui, spec.key, i, *step))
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
            widget(
                Stack::row(0.0)
                    .gap_step(gap::step::CONTROL)
                    .align(AlignSpec::Start)
                    .width(LengthSpec::Fill),
            )
            .children(steps),
        ))
        .into_any()
}

/// One step: its diagram on a tinted tile, then its number and a few words.
fn step_tile(ui: Ui, card_key: &'static str, index: usize, step: StepSpec) -> AnyView {
    let art_fn = step.art;
    let art = widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .height(LengthSpec::Px(STEP_ART_H))
            .radius(RadiusTier::Md)
            .surface(SemanticColorRole::Subtle),
    )
    .key(format!("{card_key}-step-{}-art", index + 1))
    .bind(move |tile: &mut Stack| {
        let url = art::data_url(
            art_fn,
            Chrome {
                dark: ui.chrome.chrome_dark.get(),
                accent: ui.chrome.chrome_accent.get(),
                high_contrast: ui.chrome.chrome_contrast.get(),
            },
        );
        let paint = &mut tile.layout_mut().paint;
        let changed = !matches!(
            paint.primary_background_image(),
            Some(BackgroundImage::Url { url: current, .. }) if *current == url
        );
        if changed {
            // Centred once: a tile wider than the drawing must not repeat it.
            let mut layer = BackgroundImage::url_with_fit(url, BackgroundImageFit::Contain);
            if let BackgroundImage::Url {
                position, repeat, ..
            } = &mut layer
            {
                *position = BackgroundPosition::center();
                *repeat = BackgroundRepeat::NoRepeat;
            }
            paint.background_layers = vec![layer];
        }
    });

    let mut number_style = Type::Strong.one_line();
    {
        let l = Arc::make_mut(&mut number_style.layout);
        l.width = None;
        l.flex_grow = Some(0.0);
        l.flex_shrink = Some(0.0);
    }
    let number = widget(
        Text::new((index + 1).to_string())
            .style(number_style)
            .color(SemanticColorRole::Accent),
    );

    let mut caption_style = Type::Small.style();
    {
        let l = Arc::make_mut(&mut caption_style.layout);
        l.flex_grow = Some(1.0);
        l.flex_shrink = Some(1.0);
        l.min_width = Some(LengthSpec::Px(0.0));
    }
    let caption = widget(
        Text::new(ui.now_t(step.caption_key))
            .style(caption_style)
            .color(SemanticColorRole::Text),
    );

    widget(
        Stack::column(0.0)
            .gap_step(gap::step::TIGHT)
            .with_layout(|l| {
                l.width = Some(LengthSpec::Px(0.0));
                l.min_width = Some(LengthSpec::Px(0.0));
                l.flex_grow = Some(1.0);
                l.flex_shrink = Some(1.0);
            }),
    )
    .key(format!("{card_key}-step-{}", index + 1))
    .children((
        art,
        widget(
            Stack::row(0.0)
                .gap_step(gap::step::TIGHT)
                .align(AlignSpec::Start)
                .width(LengthSpec::Fill),
        )
        .children((number, caption)),
    ))
    .into_any()
}

fn dispatch_card_action<V: nana_ui::runtime::View>(
    ui: Ui,
    kind: CardActionKind,
    in_overlay: bool,
    cx: &mut nana_ui::runtime::ViewContext<'_, V>,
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
            cx.dispatch_program_all(Msg::Window(settings_target(SettingsTarget::Stickers)));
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
            cx.dispatch_program_all(Msg::Settings(crate::msg::SettingsMsg::SetScript(true)));
            cx.dispatch_program_all(Msg::Window(WindowMsg::Show(AppWindow::Script)));
        }
        CardActionKind::OpenScriptImport => {
            close_overlay();
            cx.dispatch_program_all(Msg::Settings(crate::msg::SettingsMsg::SetScript(true)));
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
