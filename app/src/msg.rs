//! Messages into the host program. Views, background threads and the tray all
//! speak this one type; [`crate::app::App::update`] is the only place that
//! changes state.

use nanatype_audio::AudioStatus;
use nanatype_bridge::{BridgeStatus, Sink};
use nanatype_core::Cmd;
use nanatype_model::{EntranceKind, Overflow, ParamValue, Rgba8, VtsReset};
use nanatype_playback::{CueKind, QueuePolicy};
use nanatype_settings::{
    BilibiliSource, CaptureBackground, ChatPanelStyle, ChatSource, ChromeAccent, ChromeMode,
    ContrastMode, HideLatest, HistoryDirection, HistorySync, Hotkey, InputDockTab, InputMode,
    InputPresence, LyricsInterludeBehavior, LyricsNoLyricsBehavior, LyricsProvider,
    LyricsRevealMode, LyricsSecondaryLine, LyricsSingleLineMode, NameSide, Settings, SpeechBackend,
    SpeechDownloadSource, SpeechMode, SpeechModelPreset,
};

use crate::windows::{OverlayId, WindowKind};

#[path = "hotkeys.rs"]
mod hotkeys;
pub use hotkeys::{GlobalAction, Shortcut, input_message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatFilterTarget {
    History,
    Panel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatFilterField {
    Text,
    SuperChat,
    Gift,
    Member,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackAfterKind {
    Hold,
    Fade,
    Clear,
}

/// Typed settings mutations handled in [`crate::app::App`], returning exact
/// [`crate::app::shell::SettingsSections`] masks instead of diffing clones.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsMsg {
    CycleCharacter(i8),
    SelectCharacter(usize),
    AddCharacter,
    MoveCharacter {
        index: usize,
        delta: i8,
    },
    RemoveCharacter(usize),
    SetCharacterName {
        index: usize,
        name: String,
    },
    SetActiveCharacterName(String),
    SetCharacterAvatar {
        index: usize,
        path: String,
    },
    ClearCharacterAvatar(usize),
    SetCharacterColor {
        index: usize,
        color: Option<Rgba8>,
    },
    SetCharacterVoice {
        index: usize,
        voice: Option<String>,
    },
    ToggleInputMode,
    SetInputMode(InputMode),
    SetInputPresence(InputPresence),
    SetInputOpacity(f32),
    SetInputEdgeSnap(bool),
    SetQuickOpacity(f32),

    SetLocale(Option<String>),
    SetChromeMode(ChromeMode),
    SetChromeAccent(ChromeAccent),
    SetContrastMode(ContrastMode),
    SetUiScaleFollowsSystem(bool),
    SetUiScale(u32),
    SetCheckUpdates(bool),
    SetUpdateProxy(String),
    SetDiagnosticsVerbose(bool),
    SetOnboardingStep(u8),
    CompleteOnboarding,

    SetCloseAction(nanatype_settings::CloseAction),
    RestartOnboarding,
    ClaimFirstTrayHint,
    SetActiveProfile(Option<String>),
    SetProfileHotkeys(Vec<nanatype_settings::ProfileHotkey>),

    ToggleAllOverlays,
    ToggleOverlaysLock,
    SetOverlaysLockAll(bool),
    ToggleOverlayVisible(WindowKind),
    SetOverlayVisible {
        target: OverlayId,
        visible: bool,
    },
    ToggleOverlayVerticalText(OverlayId),
    SetOverlayVerticalText {
        target: OverlayId,
        vertical: bool,
    },
    SetOverlayVerticalNameSide {
        target: OverlayId,
        side: NameSide,
    },
    ToggleOverlayOnTop(OverlayId),
    SetOverlayOnTop {
        target: OverlayId,
        on_top: bool,
    },
    SetOverlayLock {
        target: OverlayId,
        lock: nanatype_settings::Lock,
    },
    SetOverlayForceUniversal {
        target: OverlayId,
        force: bool,
    },
    SetOverlayBackground {
        target: OverlayId,
        background: CaptureBackground,
    },
    SetOverlayChromaColor {
        target: OverlayId,
        color: Rgba8,
    },
    SetOverlaySkin {
        target: OverlayId,
        skin_id: String,
    },
    SetOverlaySkinOverride {
        target: OverlayId,
        skin: Option<String>,
    },
    SetOverlayTemplate {
        target: OverlayId,
        template: Option<String>,
    },
    SetOverlayTemplateParams {
        target: OverlayId,
        params: std::collections::BTreeMap<String, ParamValue>,
    },
    SetOverlaySize {
        target: OverlayId,
        size: Option<[f32; 2]>,
    },
    ClearFloatingOverlaySizes,
    SetInputVisible(bool),
    SetInputAlwaysOnTop(bool),
    ToggleInputAlwaysOnTop,
    SetDanmakuSeparateAndVisible(bool),
    AddCustomOverlay {
        template: String,
    },
    RemoveCustomOverlay(String),

    SetOutputEnabled {
        target: OverlayId,
        enabled: bool,
    },
    SetOutputStraightAlpha {
        target: OverlayId,
        straight_alpha: bool,
    },
    SetOutputSize {
        target: OverlayId,
        size: Option<[u32; 2]>,
    },
    AdjustOutputSizeSide {
        target: OverlayId,
        axis: usize,
        value: f64,
    },
    SetOutputObsSource {
        target: OverlayId,
        source: String,
    },
    SetObsEnabled(bool),
    SetObsHost(String),
    SetObsPort(u16),
    SetObsCaptions(bool),
    AddObsSceneProfile {
        scene: String,
        profile: String,
    },
    SetObsSceneProfileScene {
        index: usize,
        scene: String,
    },
    SetObsSceneProfileProfile {
        index: usize,
        profile: String,
    },
    RemoveObsSceneProfile(usize),
    SetPerformanceGpuAdapter(Option<String>),
    SetPerformanceGpuHigh(bool),
    SetPerformanceCpuHigh(bool),
    SetPerformanceCpuPerformanceCores(bool),

    SetSkin(String),
    SetSkinSingleLine(bool),
    SetSkinOverrideNameColor(Option<Rgba8>),
    SetSkinOverrideBoxColor(Option<Rgba8>),
    SetSkinOverrideAccent(Option<Rgba8>),
    SetSkinOverrideOverflow(Option<Overflow>),
    SetSkinOverrideOverflowAutoMs(Option<u32>),
    ResetSkinOverrides,
    SetSkinAdvancedEffects(bool),
    SetSkinMotion(bool),
    SetSkinFrameRate(u32),
    SetSkinHotReload(bool),

    SetPlaybackTyping(bool),
    SetPlaybackSpeedScale(f32),
    SetPlaybackPunctuationPauses(bool),
    SetPlaybackEntrance(Option<EntranceKind>),
    SetPlaybackAfterKind(PlaybackAfterKind),
    SetPlaybackAfterDelayMs(u32),
    SetPlaybackAutoAdvanceMs(Option<u32>),
    SetPlaybackQueue(QueuePolicy),
    SetPlaybackReducedMotion(bool),
    SetPlaybackMirrorStaggerMs(u32),

    SetSoundMaster(f32),
    SetSoundDevice(Option<String>),
    SetSoundPack(Option<String>),
    SetSoundEffectsVolume(f32),
    SetSoundTyping(bool),
    SetSoundTypingVolume(f32),
    SetSoundKeystroke(bool),
    SetSoundKeystrokeVolume(f32),
    SetSoundPreventOverlap(bool),

    SetStickerScale(f32),
    AddStickerFolders(Vec<std::path::PathBuf>),
    AddQuickPhrase,
    RemoveQuickPhrase(usize),
    SetQuickPhraseLabel {
        index: usize,
        label: String,
    },
    SetQuickPhraseMarkup {
        index: usize,
        markup: String,
    },
    SetQuickPhraseSend {
        index: usize,
        send: bool,
    },
    SetTelegramProxy(String),

    SetTextMatchAlert(bool),
    SetTextMatchSkipSymbols(bool),
    AddAlertWords(String),
    RemoveAlertWord(String),
    ClearAlertWords,

    ClearHotkey(Shortcut),
    ResetHotkey(Shortcut),

    SetHistoryDirection(HistoryDirection),
    SetHistoryVisibleItems(u32),
    SetHistoryMaxItems(u32),
    SetHistoryFadeAfterS(Option<u32>),
    ToggleHistoryAvatar,
    ToggleHistoryName,
    ToggleHistoryTime,
    SetHistoryAvatar(bool),
    SetHistoryName(bool),
    SetHistoryTime(bool),
    SetHistoryChatSeparate(bool),
    SetChatFilterField {
        target: ChatFilterTarget,
        field: ChatFilterField,
        enabled: bool,
    },
    ToggleChatPanelFilterField(ChatFilterField),
    SetHistoryChatMinGiftCoin(u32),
    SetHistoryShowQuote(bool),
    SetHistoryArchiveEnabled(bool),
    SetHistorySync(HistorySync),
    SetHistoryHideLatest(HideLatest),
    SetHistoryArchiveChat(bool),
    SetHistoryArchiveKeepDays(u32),
    SetChatPanelStyle(ChatPanelStyle),
    SetChatQuoteOnDisplay(bool),

    SetVoteTitle(String),
    SetVoteOptions(String),
    SetVoteSecs(u32),
    SetSongsEnabled(bool),
    SetSongKeyword(String),
    SetSongPerUser(u32),
    SetSongCap(u32),
    SetSongCancelKeyword(String),
    SetCounterLabel(String),
    SetCounterValue(i64),
    ResetCounter,
    BumpCounter(i32),
    SetKeywords(String),
    SetCountdownLabel(String),
    SetCountdownSecs(u32),
    AddTodo(String),
    ToggleTodo(usize),
    RemoveTodo(usize),
    ClearDoneTodos,
    SetCaptionSecs(u32),

    SetChatSourceEnabled {
        source: ChatSource,
        enabled: bool,
    },
    SetBilibiliSource(BilibiliSource),
    SetCometPort(u16),
    SetTwitchChannel(String),
    SetTwitchThirdPartyEmotes(bool),
    SetAvatarEnabled {
        sink: Sink,
        enabled: bool,
    },
    SetAvatarPort {
        sink: Sink,
        port: u16,
    },
    SetAvatarLipSync {
        sink: Sink,
        enabled: bool,
    },
    SetAvatarMouthParam {
        sink: Sink,
        param: String,
    },
    SetAvatarMouthAmp {
        sink: Sink,
        amp: f32,
    },
    SetAvatarResetExpressions {
        sink: Sink,
        reset: VtsReset,
    },
    SetAvatarExpressionMap {
        sink: Sink,
        key: String,
        hotkey_id: String,
    },
    SetOscEnabled(bool),
    SetOscHost(String),
    SetOscPort(u16),
    SetOscPrefix(String),
    SetWebsocketEnabled(bool),
    SetWebsocketPort(u16),

    SetSpeechMode(SpeechMode),
    SetSpeechSilenceSeconds(u32),
    SetSpeechBackend(SpeechBackend),
    SetSpeechPreset(SpeechModelPreset),
    SetSpeechDownloadSource(SpeechDownloadSource),
    SetSpeechDownloadProxy(String),
    SetSpeechDevice(Option<String>),
    SetSpeechLanguage(Option<String>),
    SetSpeechStyleEnabled(bool),
    SetSpeechStyleLearnFromEdits(bool),
    SetSpeechStyleLearnFromText(bool),
    SetSpeechStyleMaxVocabSize(usize),
    SetSpeechStyleCleanFillers(bool),
    SetSpeechStyleStripTrailingPeriod(Option<bool>),
    AddSpeechHotwords(String),
    RemoveSpeechHotword(String),
    SetTtsEnabled(bool),
    SetTtsVoice(Option<String>),
    SetTtsRate(f32),
    SetTtsVolume(f32),
    SetTtsChat(bool),
    SetTtsPaceTyping(bool),

    SetLyricsLocalDir(Option<String>),
    SetLyricsProviderEnabled {
        provider: LyricsProvider,
        enabled: bool,
    },
    MoveLyricsProvider {
        provider: LyricsProvider,
        delta: i8,
    },
    AddLyricsBlockedApp {
        app_id: String,
        clear_pinned_if_match: bool,
    },
    RemoveLyricsBlockedApp(String),
    SetLyricsSingleLine(LyricsSingleLineMode),
    SetLyricsShowNameplate(bool),
    SetLyricsSecondaryLine(LyricsSecondaryLine),
    SetLyricsRevealMode(LyricsRevealMode),
    SetLyricsPauseHideSecs(u16),
    SetLyricsNoLyrics(LyricsNoLyricsBehavior),
    SetLyricsInterlude(LyricsInterludeBehavior),
    SetLyricsInterludeGapMs(u32),
    SetLyricsFilterBrowsers(bool),
    SetLyricsPinnedApp(Option<String>),
}

/// Background system notifications handled by [`crate::app::App`].
pub enum SystemMsg {
    /// The installed font families, scanned in the background at startup.
    FontsScanned(std::sync::Arc<Vec<crate::fonts::Family>>),
    /// Output audio device names enumerated off the UI thread.
    AudioDevicesListed {
        ticket: u64,
        devices: Vec<String>,
    },
    /// Background credential store load or write failure.
    Secret(crate::app::secret::SecretEvent),
    DismissNotice(u64),
    /// The tray stops showing error notice `id` in its tooltip.
    TrayErrorExpired(u64),
}

/// Where a user-visible notice originated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeSource {
    /// A notice generated by application logic without a narrower producer.
    App = 0,
    Persist = 1,
    OverlayMenu = 2,
}

impl NoticeSource {
    pub const fn code(self) -> u64 {
        self as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTarget {
    /// Character `n`'s avatar.
    Avatar(usize),
    InsertImage,
    ImportSkin,
    ImportPackage,
    ExportSkin,
    StickerFolder,
    SpeechModelArchive,
    /// Save the session open in Settings › History as this format.
    ExportHistory(crate::archive::Format),
    ExportSettings,
    ImportSettings,
    /// A text file to import as a script.
    ScriptFile,
    /// A `.lrc` file to bind manually to the current track.
    LyricsFile,
    /// A folder of local `.lrc` / audio-matched lyrics files.
    LyricsFolder,
    /// A font file to import (see [`FontImportFor`]).
    ImportFont,
}

/// Where an imported font's family is used once it is imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontImportFor {
    /// The editor's selection, like the toolbar's font panel.
    Selection,
    /// One surface's body font in skin `skin`'s editor draft.
    SkinPane { skin: String, history: bool },
}

/// Messages intercepted and handled directly by [`crate::host::Host`] before
/// domain dispatch.
pub enum HostMsg {
    EditorContext {
        x: f32,
        y: f32,
        keyboard: bool,
    },
    EditorAction {
        action: nana_ui::runtime::TextEditAction,
    },
    /// A toast timed out or was closed; the host takes it out of its window.
    ToastDismissed(
        WindowKind,
        nana_ui::runtime::Entity<nana_ui::runtime::Toast>,
    ),
    /// Show or close the independent floating popup window above Input.
    SetInputPopup(crate::ui::InputPopupPanel),
    /// Flush debounced window geometry persistence after a move.
    SaveGeometry,
}

pub enum Msg {
    // ---- Host fast paths ---------------------------------------------------
    /// Handled on the window host before [`crate::app::App::update`] dispatch.
    Host(HostMsg),

    // ---- Core, Settings & Hotkeys ------------------------------------------
    /// A session command (send, continue, draft changed…).
    Core(Cmd),
    /// Typed settings mutation.
    Settings(SettingsMsg),
    Hotkey(GlobalAction),
    /// Start recording a chord for an action; `None` stops recording.
    RecordHotkey(Option<Shortcut>),
    /// A chord was captured while recording.
    HotkeyCaptured(Hotkey),
    HotkeyStatus(std::collections::HashMap<GlobalAction, crate::services::hotkeys::HotkeyState>),

    // ---- System, Files, Diagnostics & Shell --------------------------------
    System(SystemMsg),
    PickFile(FileTarget),
    /// Pick a font file, import it and use its family where asked.
    ImportFont(FontImportFor),
    OpenFolder(std::path::PathBuf),
    /// Package recent logs for a bug report (About page).
    ExportDiagnostics,
    DiagnosticsExported(Result<std::path::PathBuf, String>),
    /// Open a web page in the default browser.
    OpenUrl(&'static str),
    CopyText(String),
    PlaySample,
    /// Ask VTube Studio or NanaLive for a plugin token.
    AvatarAuthorize(nanatype_bridge::Sink),
    /// List the avatar app's hotkeys again.
    AvatarRefresh(nanatype_bridge::Sink),
    /// Once a second while a custom overlay with a clock binding is active.
    SceneTick,
    /// Zero the live chat totals that `chat.*` bindings show.
    ResetChatStats,
    /// Run a danmaku vote or the song queue.
    Interact(InteractMsg),
    /// Release paused output resources at their bounded deadline.
    OutputCleanup,
    /// A scheduled wake from the timer thread.
    Wake {
        epoch: u64,
        reason: nanatype_playback::WakeReason,
    },
    /// A visual or broadcast cue reached its time.
    Cue(CueKind),
    Audio(AudioStatus),
    RefreshAudio,
    Bridge(BridgeStatus),
    /// Send the quick bar's line as plain text and hide the bar.
    QuickSend(String),
    /// Hide the quick bar (Esc, or it lost focus), dropping its line.
    QuickHide,
    /// Show a message in the status line.
    Notice {
        text: String,
        error: bool,
        source: NoticeSource,
    },
    Quit,

    // ---- Domain Modules ----------------------------------------------------
    Speech(SpeechMsg),
    Script(ScriptMsg),
    Tts(TtsMsg),
    Package(PackageMsg),
    Editor(EditorMsg),
    Window(WindowMsg),
    Skin(SkinMsg),
    Sticker(StickerMsg),
    Chat(ChatMsg),
    Twitch(TwitchMsg),
    BliveFeed(BliveFeedMsg),
    Obs(ObsMsg),
    #[cfg(feature = "updates")]
    Update(UpdateMsg),
    History(HistoryMsg),
    Backup(BackupMsg),
    Profile(ProfileMsg),
    Lyrics(LyricsMsg),
}

/// The streamer's controls for danmaku votes and song requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractMsg {
    /// Open a vote with the title and options in settings.
    StartVote,
    EndVote,
    ClearVote,
    /// Play the next request (or stop when the queue is empty).
    NextSong,
    RemoveSong(u64),
    ClearSongs,
    /// Start a vote, or end the one running.
    ToggleVote,
    /// Start, pause or resume the countdown.
    ToggleCountdown,
    ResetCountdown,
}

pub enum LyricsMsg {
    ToggleEnabled,
    Event(nanatype_lyrics::LyricsEvent),
    NudgeOffset(i32),
    ResetOffset,
    SelectCandidate(usize),
    RefreshSearch,
    ClearManualFile,
    SetManualFile(std::path::PathBuf),
    ClearCache,
    Tick(u64),
}

pub enum SpeechMsg {
    Toggle,
    Resume,
    Edit,
    Event(u64, nanatype_speech::Event),
    Tick(u64, u64),
    Refresh,
    Inventory(nanatype_speech::Inventory),
    DownloadPreset(nanatype_settings::SpeechModelPreset),
    DeletePreset(nanatype_settings::SpeechModelPreset),
    CancelDownload,
    DownloadProgress(u64, nanatype_speech::download::DownloadProgress),
    DownloadFinished(
        u64,
        nanatype_settings::SpeechModelPreset,
        std::result::Result<(), nanatype_speech::Error>,
    ),
    ImportFinished(
        u64,
        nanatype_settings::SpeechModelPreset,
        std::result::Result<(), nanatype_speech::Error>,
    ),
    RefreshStyleFromHistory,
    StyleMined(u64, nanatype_speech::style::SpeechStyleProfile),
    ClearLearnedStyle,
    OpenWebBridge,
}

/// Script mode: import a script and move through its lines.
pub enum ScriptMsg {
    /// Open the import form, empty or (`edit`) with the current script.
    OpenImport {
        edit: bool,
    },
    CancelImport,
    /// Fill the import form from a text file.
    PickFile,
    /// Cut the form's text into lines and hold the first.
    Start,
    /// Drop the script and go back to compose mode.
    Close,
    /// Hold the line before the current one again.
    Back,
    /// Pass over the current line without sending it.
    Skip,
    Jump(usize),
    /// Read it again from the first line.
    Restart,
}

pub enum TtsMsg {
    Event(nanatype_tts::Event),
    /// List the installed voices again.
    Refresh,
    /// Say a sample in a character's voice (`None`: the default voice).
    Test(Option<usize>),
}

pub enum PackageMsg {
    RequestActivation(String),
    ConfirmActivation,
    CancelActivation,
    /// Switch a whole package on or off. On asks for the script review of
    /// a functional package; off hides what it offers and stops its script.
    SetEnabled(String, bool),
    /// Stop/disable or request consent for only a package's runtime script,
    /// leaving any skin, template, resource, or sound capabilities intact.
    SetScriptEnabled(String, bool),
    Refresh,
    Remove(String),
    /// A running plugin's package folder (or a dependency's) changed on disk.
    PluginPackagesChanged,
    /// Fresh digests for running plugins, reviewed off the UI thread.
    PluginPackagesReviewed(Vec<(String, u64, Result<String, String>)>),
    /// Enabled plugins reviewed off the UI thread by sync `ticket`.
    PluginsReviewed {
        ticket: u64,
        reviews: crate::plugins::Reviews,
    },
    /// Package rows with verified signatures, from listing `ticket`.
    Listed {
        ticket: u64,
        rows: Vec<crate::plugins::PackageRow>,
    },
    /// A package archive was inspected and installed off the UI thread.
    Installed(
        Result<
            (
                nanatype_theme::InstallOutcome,
                Box<nanatype_theme::SkinRegistry>,
            ),
            Vec<nanatype_theme::SkinDiagnostic>,
        >,
    ),
    /// A package export finished off the UI thread.
    Exported(Result<(), String>),
    /// A fresh snapshot for the current activation review or confirmation request.
    ReviewReady {
        ticket: u64,
        result: Result<std::sync::Arc<crate::plugins::ActivationReview>, String>,
    },
    PluginCommand {
        id: String,
        command: String,
    },
    PluginResult {
        id: String,
        generation: u64,
        response: Box<nanatype_plugins::ScriptResponse>,
    },
}

pub enum EditorMsg {
    /// A formatting action from the toolbar or a shortcut.
    Tool(Tool),
    /// A raw editor command (scripted demos; phrase insertion).
    Command(nana_ui::runtime::RichEditCommand),
    /// The rich editor's document changed.
    Changed(nana_ui_core::RichText),
    /// The rich editor's selection moved (byte offsets).
    Selection(std::ops::Range<usize>),
    /// The `@` / `/` completion list.
    Complete(Complete),
    /// The rich editor found no text to paste (try an image).
    Paste,
    InsertPhrase(usize),
    /// Replace the entire draft with plain text (used by onboarding sample).
    ReplaceText(String),
    /// Break the line at the caret (the input window's newline key).
    InsertNewline,
}

pub enum WindowMsg {
    Toggle(WindowKind),
    Show(WindowKind),
    OverlayAction(
        crate::windows::OverlayId,
        crate::services::overlay_menu::Action,
    ),
    HideInput,
    Reset(WindowKind),
    ResetOverlay(crate::windows::OverlayId),
    /// [`Self::Reset`] for every floating window the input's Output card
    /// lists: Display, History, Danmaku, Lyrics and Script.
    ResetFloating,
    OpenSettings,
    SettingsPage(crate::ui::settings::Page),
    /// Jump directly to a Settings page, sub-tab, and optional Advanced drawer.
    SettingsTarget {
        page: crate::ui::settings::Page,
        subtab: usize,
        advanced: bool,
    },
    /// The live-platforms page, open at this platform.
    SettingsPlatform(crate::ui::sources::PlatformTab),
    /// A second instance asked us to come forward.
    SecondInstance,
    /// The monitor layout was read.
    Displays(Vec<nanatype_settings::MonitorInfo>),
    /// Close the system-tray guide popup (guarded by epoch when scheduled by timer).
    DismissTrayHint(Option<u64>),
    /// User chose an action in the in-window Input close confirmation prompt.
    ConfirmClose {
        quit: bool,
        remember: bool,
    },
    /// User dismissed the close confirmation prompt without closing or quitting.
    CancelClose,
    /// Dismiss the "no display output enabled" hint banner in Input.
    DismissNoOutputHint,
    /// Show or close the independent floating popup window above Input.
    SetInputPopup(crate::ui::InputPopupPanel),
    /// Snap Input to the nearest monitor work-area edge if the epoch is current.
    SnapInput(u64),
    /// Flush debounced window geometry persistence after a move.
    SaveGeometry,
    /// The input sidebar's panel, chat pin or fold changed: show it, save it,
    /// and update the tray.
    Dock(nanatype_settings::InputDockLayout),
    /// Open this sidebar panel, or toggle the popup when it is open.
    DockTab(InputDockTab),
    /// Reopen the first-run onboarding guide from step 0 and clear step progress.
    RestartOnboarding,
    /// The input window's native handle (for the summon hotkey).
    InputHwnd(isize),
    /// The quick input bar's native handle (for the summon hotkey).
    QuickHwnd(isize),
}

pub enum SkinMsg {
    Delete(String),
    Export(String),
    Duplicate(String),
    /// A file of the active (folder) skin changed and hot reload is on.
    FilesChanged,
    /// Background layout materials finished; re-project the views using them.
    LayoutMaterialsReady,
    ScanReady {
        ticket: u64,
        result: Result<Box<crate::services::watch::PreparedSkins>, String>,
    },
    /// Prepare only the selected preview; static selection must not start motion.
    PreparePreview {
        id: String,
        play: bool,
    },
    /// A skin preview finished preparing in the background.
    PreviewReady {
        ticket: u64,
        result: Result<Box<crate::ui::PreparedPreview>, String>,
    },
    SavePersonalization {
        id: String,
        profile: nanatype_settings::SkinPersonalization,
    },
    /// Skin sounds finished decoding.
    SoundsLoaded {
        ticket: u64,
        bank: crate::services::sounds::Bank,
        keystroke_profile: crate::services::sounds::KeystrokeProfile,
        errors: Vec<String>,
    },
}

pub enum StickerMsg {
    /// A sticker file changed on disk.
    AssetsChanged,
    Event(crate::stickers::Event),
    Download(crate::stickers::Preset),
    Retry(std::path::PathBuf),
    Remove(std::path::PathBuf),
    Repository(std::path::PathBuf),
    ImportFolders(Vec<std::path::PathBuf>),
    Telegram(crate::stickers::telegram::Command),
    TelegramEvent(crate::stickers::telegram::Event),
}

pub enum ChatMsg {
    /// A burst of chat messages coalesced on the ingest worker.
    Batch(Vec<std::sync::Arc<crate::chat::ChatMessage>>),
    /// A referenced picture is now in the local cache. Never adds messages.
    AssetReady(nanatype_model::AssetRef),
    /// Quote the message when `reply` is true; otherwise insert its author
    /// label at the caret.
    Mention { seq: u64, reply: bool },
    /// Move the chat selection by this many messages: up from none selects
    /// the newest, down past the newest selects none.
    Select(i32),
    /// [`Self::Mention`] for the selected message, or the newest.
    MentionSelected { reply: bool },
    /// Drop the pending reply.
    ClearReply,
    /// Empty the chat panel.
    Clear,
    /// Show live chat in the input sidebar, or put it away.
    Toggle,
    /// Bring the input window forward with live chat in view.
    Show,
}

pub enum TwitchMsg {
    Event(nanatype_chat::twitch::SessionEvent),
    Login,
    CancelLogin,
    /// Open twitch.tv/activate for the pending device code.
    OpenActivation,
    Refresh,
    Logout,
    SendToggle,
    SendConfirm(bool),
    Retry(nanatype_model::LineId),
    SkipFailed(nanatype_model::LineId),
}

pub enum BliveFeedMsg {
    /// One of the Bilibili-shaped chat connections reported.
    Event(crate::ui::BliveFeedKind, nanatype_chat::blive::BliveEvent),
    /// A chat page's OBS link the user pasted, blivechat's or LAPLACE's:
    /// what it connects to goes to the settings, a 身份码 or token in it to
    /// the system's secret store.
    Link(String),
    /// Clear saved Bilibili OBS link & credentials.
    ClearLink,
    /// Retry the active Bilibili link feed after an error or fatal state.
    Reconnect,
}

pub enum ObsMsg {
    /// The obs-websocket connection reported.
    Event(nanatype_bridge::obs::ObsEvent),
    /// Keep this obs-websocket password in the system's secret store; empty
    /// forgets it.
    Password(String),
    /// Give this window's OBS source a bounding box at its drawn size.
    FitBounds(crate::windows::OverlayId),
    /// Download the OBS Spout2 plugin installer, then start it.
    InstallSpoutPlugin,
    /// The Spout2 plugin download reported.
    SpoutPlugin(crate::services::spout_plugin::Event),
}

#[cfg(feature = "updates")]
pub enum UpdateMsg {
    /// The update checker reported.
    Event(crate::services::updater::Event),
    Check,
    Download,
    Cancel,
    /// Open the downloaded installer (or its folder).
    Install,
    /// Stop reminding about the release on offer.
    Skip,
    OpenNotes,
}

/// Saved history (Settings › History).
pub enum HistoryMsg {
    /// The saved sessions, newest first, listed off the UI thread.
    Listed(Vec<crate::archive::Session>),
    /// Show this session's lines; `None` closes the viewer.
    Open(Option<String>),
    Loaded {
        name: String,
        records: Result<Vec<crate::archive::Record>, String>,
        assets: Vec<nanatype_model::AssetRef>,
    },
    /// List a page of the open session's earlier lines.
    Earlier,
    /// Ask where to save the open session.
    Export(crate::archive::Format),
    Exported(Result<std::path::PathBuf, String>),
    Delete(String),
    OpenFolder,
}

/// Settings export, import, reset and the backup kept before them
/// (Settings › General).
pub enum BackupMsg {
    /// Ask where to save an export.
    Export,
    /// The export's path and how many avatars stayed behind.
    Exported(Result<(std::path::PathBuf, usize), String>),
    /// Ask which file to import.
    Import,
    /// A chosen file was read, checked and migrated off the UI thread.
    Checked(Result<Box<nanatype_settings::Incoming>, nanatype_settings::ImportError>),
    /// Apply the checked import, merged into these settings or in their
    /// place; `None` drops it.
    Confirm(Option<nanatype_settings::ImportMode>),
    /// The import's avatars are written; apply its settings.
    Unpacked(Box<Settings>, Option<Box<nanatype_settings::GeometryStore>>),
    /// Everything back to defaults (asked first on the page).
    Reset,
    /// Back to the settings before the last import, reset or restore.
    Restore,
    Restored(Result<Box<Settings>, String>),
}

/// Named snapshots of the profile-scoped settings (Settings › General).
pub enum ProfileMsg {
    /// Save the current settings as a new profile with this name.
    SaveAs(String),
    /// Save the current settings into this profile.
    Update(String),
    Switch(String),
    /// Switch to the profile after the active one in the list.
    Next,
    Rename {
        id: String,
        name: String,
    },
    Duplicate(String),
    Delete(String),
}

/// A toolbar or shortcut action on the draft, applied to the rich editor's
/// selection.
#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    Bold,
    Italic,
    Underline,
    Strike,
    Color(nanatype_model::Rgba8),
    ResetColor,
    /// Relative size, fixed pixels, or None to inherit the skin.
    Size(Option<nanatype_model::Size>),
    Font(Option<nanatype_model::FontSlot>),
    Align(Option<nanatype_model::ParagraphAlign>),
    Stroke(Option<nanatype_model::Stroke>),
    Shadow(Option<nanatype_model::Shadow>),
    Ruby(String),
    /// Toggle a looping effect; at other values it replaces the same kind.
    Effect(nanatype_model::Continuous),
    /// Toggle bold, spaced, one-character-at-a-time emphasis.
    Emphasis(nanatype_model::Emphasis),
    /// An entrance; `None` takes the skin's duration.
    Entrance(nanatype_model::EntranceKind, Option<u16>),
    ClearEntrance,
    Pace(nanatype_model::Pace),
    /// Insert a marker or a picture at the caret.
    Insert(nanatype_model::Inline),
    ClearFormat,
}

/// The `@` / `/` completion list's keys and clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Complete {
    /// Fill in this row, or the chosen one.
    Accept(Option<usize>),
    /// Move the choice by rows.
    Move(i32),
    /// Close the list until another token starts.
    Dismiss,
}
