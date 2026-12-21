//! Reactive UI state shared across NanaType windows.
//!
//! [`Ui`] is `Copy` so views capture it freely. Its skin-renderer portion
//! lives in [`Stage`] (accessed via [`std::ops::Deref`]), while application
//! state is grouped by domain into cohesive `Copy` sub-structs.

use std::collections::HashMap;
use std::sync::Arc;

use nana_ui::runtime::view::{Computed, NodeRef, Signal, computed, node_ref, signal};
use nanatype_model::ChatRef;
use nanatype_settings::Settings;
use nanatype_skin::PreparedSkin;

use crate::i18n::Locale;
use crate::msg::{GlobalAction, Shortcut};
use crate::output::{OutputStatuses, RuntimeOutputSizes};
use crate::services::hotkeys::HotkeyState;

use super::{
    AudioStatusUi, ChatSourceUi, InputPopupPanel, LinkStatus, Notice, Performance, SkinPreview,
    SkinRow, SoundPackRow, Stage, StickerRow, plugins, settings, sources,
};

#[derive(Default)]
pub(crate) struct CompletionRowNodes {
    pub(crate) token: u64,
    pub(crate) items_ptr: usize,
    pub(crate) nodes: Vec<Option<nana_ui::runtime::StableNodeId>>,
}

#[derive(Clone, Copy)]
pub struct InputUi {
    /// Actual input client width, published by its layout (also in headless views).
    pub width: Signal<f32>,
    /// Actual input client height, beside `width`.
    pub height: Signal<f32>,
    /// Actual composer toolbar width, published by its layout.
    pub toolbar_width: Signal<f32>,
    /// Control-group fold bitmask in the input controls palette.
    pub dock: Signal<u8>,
    /// Monotonic draft mutation & IME composition fence shared across routing,
    /// `DraftController`, and speech dictation.
    pub draft_fence: Signal<crate::app::draft::DraftFence>,
    /// What alerting auto-match rules find in the draft; empty while none
    /// alerts.
    pub draft_alerts: Computed<Arc<Vec<String>>>,
    /// Whether the input window is shown by the application's presence policy.
    pub shown: Signal<bool>,
    /// Active floating popover panel inside the Input Workbench.
    pub popup: Signal<InputPopupPanel>,
    /// Whether the QQ-style live chat pane is expanded above the Input composer.
    pub chat_open: Signal<bool>,
    /// Whether the in-window close confirmation card is open on Input.
    pub close_prompt_open: Signal<bool>,
    /// Shown when `Cmd::Send` runs while both display overlay and display output are off.
    pub no_output_hint: Signal<bool>,
    /// The quick input bar's line, cleared once sent or dismissed.
    pub quick_text: Signal<String>,
    /// The `@` / `/` list open over the editor.
    pub completion: Signal<Option<Arc<crate::completion::CompletionView>>>,
    /// Where the list shows in the input window (left, top), placed by the
    /// host from the editor's layout; none until it has been.
    pub completion_at: Signal<Option<[f32; 2]>>,
    #[doc(hidden)]
    pub completion_node: NodeRef,
    pub(crate) completion_scroll: NodeRef,
    pub(crate) completion_row_nodes: Signal<Arc<std::sync::Mutex<CompletionRowNodes>>>,
    /// The script being read; `None` without one.
    pub script: Signal<Option<Arc<crate::app::script::View>>>,
    /// The script import form, while it is open.
    pub script_form: Signal<Option<Arc<crate::app::script::Form>>>,
    /// Whether the standalone Script companion window is currently wanted open.
    pub script_window_open: Signal<bool>,
    /// Whether the OBS/stream playbook sheet is open.
    pub playbook_open: Signal<bool>,
    /// Height of the card stack floating over the chat feed, so the feed
    /// keeps its newest rows clear of it.
    pub card_stack_h: Signal<f32>,
    /// The custom scene whose card is open (`InputPopupPanel::Scene`).
    pub scene_card: Signal<Option<String>>,
}

pub(crate) type ChatRowNodes = Arc<std::sync::Mutex<HashMap<u64, (u64, NodeRef)>>>;

#[derive(Clone, Copy)]
pub struct ChatUi {
    /// Live chat, oldest first (capped).
    pub messages: Signal<Arc<Vec<Arc<crate::chat::ChatMessage>>>>,
    /// O(1) index of `messages` by `seq`.
    pub index: Computed<Arc<HashMap<u64, usize>>>,
    /// The chat message the next sent line answers.
    pub reply: Signal<Option<ChatRef>>,
    /// The sidebar chat's width, so its rows can lay text out to it.
    pub width: Signal<f32>,
    /// Last chat action, retained while editing its reply.
    pub target: Signal<Option<u64>>,
    pub(crate) scroll: NodeRef,
    pub follow: Signal<bool>,
    pub(crate) feed_seqs: Signal<Arc<Vec<Option<u64>>>>,
    pub(crate) row_nodes: Signal<ChatRowNodes>,
    /// Unified Bilibili-shaped chat feed status (`blivechat`, `LAPLACE`, `彗星号`).
    pub source: Signal<Arc<ChatSourceUi>>,
    pub twitch: Signal<Arc<crate::app::twitch::State>>,
}

#[derive(Clone, Copy)]
pub struct SettingsUi {
    /// Active Settings page and sub-tab route. Preview animations run while
    /// the merged appearance page shows a skin, library or component preview.
    pub route: Signal<settings::SettingsRoute>,
    /// The platform the live-platforms settings page shows.
    pub platform_tab: Signal<sources::PlatformTab>,
    pub pulse_ms: Signal<u64>,
    /// Whether `settings.json` was loaded from a newer schema in read-only mode.
    pub readonly: Signal<bool>,
    /// Search query in the Settings window.
    pub search: Signal<String>,
    /// Whether the advanced settings section/drawer is expanded.
    pub advanced_open: Signal<bool>,
    /// The skin library shows cards (`true`) or the list; kept while the
    /// user visits other pages.
    pub skins_grid: Signal<bool>,
    /// The merged skin-and-components page shows its skin library instead
    /// of the list; navigating to a page closes it.
    pub skins_library: Signal<bool>,
    /// The merged skin-and-components page shows the active skin's preview,
    /// parameters and presets instead of the list.
    pub skin_settings: Signal<bool>,
    /// The component whose own page shows under Components in place of the
    /// list; navigating to a page closes it.
    pub component: Signal<Option<crate::windows::OverlayId>>,
    /// The character menu at the top of Appearance & Playback is open: its
    /// own trigger, and every "edit characters" link elsewhere, open it.
    pub character_menu: Signal<bool>,
    /// Which packages the Packages page lists; kept while the user visits
    /// other pages.
    pub packages_filter: Signal<plugins::PackageFilter>,
    pub recording: Signal<Option<Shortcut>>,
    pub hotkeys: Signal<Arc<HashMap<GlobalAction, HotkeyState>>>,
    /// The system's text size as a factor, as last reported; `None` where it
    /// has none (macOS, Linux), which hides "Follow system" for the UI scale.
    pub system_text_scale: Signal<Option<f32>>,
    /// Saved history sessions and the one open in the viewer.
    pub archive: Signal<Arc<crate::archive::View>>,
    /// Settings export, import, backup and profiles.
    pub backup: Signal<Arc<crate::app::backup::View>>,
    /// A setting to scroll to once its page has laid out, and when it was
    /// asked for; cleared when done.
    pub reveal: Signal<Option<(settings::SettingsAnchor, std::time::Instant)>>,
    /// The Settings page's scroll view.
    pub(crate) scroll: NodeRef,
}

#[derive(Clone, Copy)]
pub struct OnboardingUi {
    /// The first-run guide's step, 0-based; kept while the user opens real controls.
    pub step: Signal<u8>,
    /// Layout node refs for onboarding target controls and stage container.
    pub(crate) stage_node: NodeRef,
    pub(crate) anchor_appearance: NodeRef,
    pub(crate) anchor_output: NodeRef,
    pub(crate) anchor_cards: NodeRef,
    pub(crate) anchor_tools: NodeRef,
    /// Measured horizontal centers (relative to the onboarding stage's left edge)
    /// for `[Appearance, Output, Cards, ToolsAndMore]`.
    pub target_x: Signal<[Option<f32>; 4]>,
}

#[derive(Clone, Copy)]
pub struct PluginsUi {
    pub packages: Signal<Arc<Vec<crate::plugins::PackageRow>>>,
    pub errors: Signal<Arc<HashMap<String, String>>>,
    pub validation_diagnostics:
        Signal<Arc<HashMap<String, Vec<crate::ui::scene::PackageDiagnostic>>>>,
    pub import_diagnostic: Signal<Option<String>>,
    pub activation: Signal<Option<Arc<crate::plugins::ActivationReview>>>,
    pub source_trusted: Signal<bool>,
    pub activation_busy: Signal<bool>,
    pub activation_error: Signal<Option<String>>,
}

#[derive(Clone, Copy)]
pub struct MediaUi {
    pub speech: Signal<Arc<crate::app::speech::State>>,
    pub lyrics: Signal<Arc<crate::app::lyrics::UiState>>,
    /// The system's voices for reading aloud, once listed.
    pub tts_voices: Signal<Arc<Vec<nanatype_tts::Voice>>>,
    /// The font families imported into NanaType's font folder.
    pub user_fonts: Signal<Arc<Vec<crate::fonts::Family>>>,
    /// Every family the font pickers offer: built-in, installed (once
    /// scanned) and imported.
    pub font_catalog: Signal<Arc<Vec<crate::fonts::Family>>>,
    pub skins: Signal<Arc<Vec<SkinRow>>>,
    /// The skin preview's prepared stage, kept while the page is away so
    /// coming back shows it at once.
    pub skin_preview: Signal<Option<Arc<SkinPreview>>>,
    pub sound_packs: Signal<Arc<Vec<SoundPackRow>>>,
    pub stickers: Signal<Arc<Vec<StickerRow>>>,
    pub sticker_packs: Signal<Arc<Vec<crate::stickers::PackRow>>>,
    pub telegram: Signal<Arc<crate::stickers::telegram::State>>,
}

#[derive(Clone, Copy)]
pub struct StatusUi {
    pub notices: Signal<Arc<Vec<Notice>>>,
    pub queued: Signal<usize>,
    pub playback: Signal<nanatype_core::PlaybackStatus>,
    pub audio: Signal<Arc<AudioStatusUi>>,
    pub links: Signal<Arc<LinkStatus>>,
    pub output: Signal<Arc<OutputStatuses>>,
    /// Live OBS bounding-box sizes per output window (never stored in Settings).
    pub runtime_output_sizes: Signal<RuntimeOutputSizes>,
    /// The OBS link and its program scene.
    pub obs: Signal<Arc<crate::app::obs::State>>,
    /// The OBS Spout2 plugin installer download.
    pub spout_plugin: Signal<Arc<crate::services::spout_plugin::State>>,
    #[cfg(feature = "updates")]
    pub update: Signal<Arc<crate::app::update::State>>,
    pub performance: Signal<Arc<Performance>>,
    pub diagnostics: Signal<Arc<Vec<String>>>,
}

/// Shared reactive state. `Copy`: views capture it freely. The skin
/// renderer's part is the [`Stage`] it derefs to.
#[derive(Clone, Copy)]
pub struct Ui {
    pub stage: Stage,
    pub input: InputUi,
    pub chat: ChatUi,
    pub settings_ui: SettingsUi,
    pub onboarding: OnboardingUi,
    pub plugins: PluginsUi,
    pub media: MediaUi,
    pub status: StatusUi,
}

impl std::ops::Deref for Ui {
    type Target = Stage;
    fn deref(&self) -> &Stage {
        &self.stage
    }
}

impl Ui {
    pub fn new(settings: Arc<Settings>, skin: Arc<PreparedSkin>, locale: Locale) -> Self {
        let route = signal(settings::SettingsRoute::General);
        // The guide reopens on the step it was left at.
        let onboard_step = signal(settings.general.onboarding_step);
        let settings_search = signal(String::new());
        let settings_advanced_open = signal(false);
        let settings_skins_library = signal(false);
        let settings_skin = signal(false);
        let settings_component = signal(None);
        let playbook_open = signal(false);
        let input_dock = settings.input.folded_controls;
        let chat_open = settings.input.chat_open;
        let mut stage = Stage::new(settings, skin, locale);
        stage.chrome.live_preview = computed(move || {
            route.get()
                == settings::SettingsRoute::LookPlayback(settings::LookPlaybackTab::Components)
                && (settings_skins_library.get()
                    || settings_skin.get()
                    || settings_component.get().is_some())
                && !playbook_open.get()
                && settings_search.with(String::is_empty)
        });
        let chat_messages = signal(Arc::new(Vec::<Arc<crate::chat::ChatMessage>>::new()));
        let chat_index = computed(move || {
            Arc::new(
                chat_messages
                    .with(|rows| rows.iter().enumerate().map(|(i, m)| (m.seq, i)).collect()),
            )
        });
        let draft_alerts = draft_alerts(stage.chrome.settings, stage.editor.draft);
        Self {
            stage,
            input: InputUi {
                width: signal(crate::windows::INPUT_SIZE.0),
                height: signal(crate::windows::INPUT_SIZE.1),
                toolbar_width: signal(
                    crate::windows::INPUT_SIZE.0
                        - 2.0 * (crate::ui::kit::inset::BAR_Y + crate::ui::kit::HAIRLINE),
                ),
                dock: signal(input_dock),
                draft_fence: signal(crate::app::draft::DraftFence::default()),
                draft_alerts,
                shown: signal(true),
                popup: signal(InputPopupPanel::None),
                chat_open: signal(chat_open),
                close_prompt_open: signal(false),
                no_output_hint: signal(false),
                quick_text: signal(String::new()),
                completion: signal(None),
                completion_at: signal(None),
                completion_node: node_ref(),
                completion_scroll: node_ref(),
                completion_row_nodes: signal(Arc::default()),
                script: signal(None),
                script_form: signal(None),
                script_window_open: signal(false),
                playbook_open,
                card_stack_h: signal(0.0),
                scene_card: signal(None),
            },
            chat: ChatUi {
                messages: chat_messages,
                index: chat_index,
                reply: signal(None),
                width: signal(400.0),
                target: signal(None),
                scroll: node_ref(),
                follow: signal(true),
                feed_seqs: signal(Arc::default()),
                row_nodes: signal(Arc::default()),
                source: signal(Arc::new(ChatSourceUi::default())),
                twitch: signal(Arc::new(crate::app::twitch::State::default())),
            },
            settings_ui: SettingsUi {
                route,
                platform_tab: signal(sources::PlatformTab::ALL[0]),
                pulse_ms: signal(0),
                readonly: signal(false),
                search: settings_search,
                advanced_open: settings_advanced_open,
                skins_grid: signal(true),
                skins_library: settings_skins_library,
                skin_settings: settings_skin,
                component: settings_component,
                character_menu: signal(false),
                packages_filter: signal(plugins::PackageFilter::All),
                recording: signal(None),
                hotkeys: signal(Arc::new(HashMap::new())),
                system_text_scale: signal(None),
                archive: signal(Arc::new(crate::archive::View::default())),
                backup: signal(Arc::new(crate::app::backup::View::default())),
                reveal: signal(None),
                scroll: node_ref(),
            },
            onboarding: OnboardingUi {
                step: onboard_step,
                stage_node: node_ref(),
                anchor_appearance: node_ref(),
                anchor_output: node_ref(),
                anchor_cards: node_ref(),
                anchor_tools: node_ref(),
                target_x: signal([None; 4]),
            },
            plugins: PluginsUi {
                packages: signal(Arc::new(Vec::new())),
                errors: signal(Arc::new(HashMap::new())),
                validation_diagnostics: signal(Arc::new(HashMap::new())),
                import_diagnostic: signal(None),
                activation: signal(None),
                source_trusted: signal(false),
                activation_busy: signal(false),
                activation_error: signal(None),
            },
            media: MediaUi {
                speech: signal(Arc::new(crate::app::speech::State::default())),
                lyrics: signal(Arc::new(crate::app::lyrics::UiState::default())),
                tts_voices: signal(Arc::new(Vec::new())),
                user_fonts: signal(Arc::new(Vec::new())),
                font_catalog: signal(Arc::new(crate::fonts::catalog(&[], &[]))),
                skins: signal(Arc::new(Vec::new())),
                skin_preview: signal(None),
                sound_packs: signal(Arc::new(Vec::new())),
                stickers: signal(Arc::new(Vec::new())),
                sticker_packs: signal(Arc::new(Vec::new())),
                telegram: signal(Arc::new(Default::default())),
            },
            status: StatusUi {
                notices: signal(Arc::new(Vec::new())),
                queued: signal(0),
                playback: signal(nanatype_core::PlaybackStatus::Idle),
                audio: signal(Arc::new(AudioStatusUi::default())),
                links: signal(Arc::new(LinkStatus::default())),
                output: signal(Arc::new(OutputStatuses::default())),
                runtime_output_sizes: signal(RuntimeOutputSizes::default()),
                obs: signal(Arc::new(crate::app::obs::State::default())),
                spout_plugin: signal(Arc::new(crate::services::spout_plugin::State::default())),
                #[cfg(feature = "updates")]
                update: signal(Arc::new(crate::app::update::State::default())),
                performance: signal(Arc::new(Performance::default())),
                diagnostics: signal(Arc::new(Vec::new())),
            },
        }
    }
}

/// The auto-match rules that point text out while typing, compiled again
/// only when the rules change, not on every other settings edit.
pub(crate) fn alert_rules(
    settings: Signal<Arc<Settings>>,
) -> Computed<Arc<nanatype_markup::rules::Rules>> {
    use nanatype_markup::rules::{RuleSpec, Rules};
    // Settings change often (every slider step); the rules themselves rarely.
    let source = computed(move || settings.with(|s| s.text_match.clone()));
    computed(move || {
        Arc::new(source.with(|t| {
            Rules::new(t.active_rules().filter(|r| r.alert).map(|r| RuleSpec {
                pattern: &r.pattern,
                ignore_case: r.ignore_case,
                look: &r.look,
                alert: true,
            }))
        }))
    })
}

/// What the alerting auto-match rules find in `draft`, distinct and in
/// order; empty when none alerts.
fn draft_alerts(
    settings: Signal<Arc<Settings>>,
    draft: Signal<Arc<nanatype_model::Document>>,
) -> Computed<Arc<Vec<String>>> {
    let rules = alert_rules(settings);
    computed(move || {
        let rules = rules.get();
        if !rules.alerts_any() {
            return Arc::new(Vec::new());
        }
        Arc::new(draft.with(|d| rules.alerts(&d.plain_text())))
    })
}
