//! OS shell state: paths, persistence, windows, quick bar, tray, hotkeys,
//! outputs, dialogs, toasts, and section-scoped settings diffing.

use std::collections::HashMap;

use crate::locale_of;
use nana_ui_platform::host::WindowCommand;
use nanatype_settings::Settings;

use crate::msg::FileTarget;
use crate::output::OutputManager;
use crate::paths::Paths;
use crate::services::hotkeys::Hotkeys;
use crate::services::persist::Persist;
use crate::services::tray::Tray;
use crate::ui::feedback::ToastRequest;
use crate::windows::{QuickBarState, WindowManager};

pub struct ShellState {
    pub(super) paths: Paths,
    pub(super) readonly_settings: bool,
    pub(super) persist: Persist,
    pub hotkeys: Hotkeys,
    pub(super) tray: Option<Tray>,
    pub windows: WindowManager,
    pub geometry_save_scheduled: bool,
    pub quick: QuickBarState,
    pub(super) input_visible: bool,
    pub output: OutputManager,
    pub(super) backup: super::backup::Backup,
    pub(super) next_notice: u64,
    pub(super) dialogs: HashMap<u64, FileTarget>,
    pub(super) next_dialog: u64,
    pub commands: Vec<WindowCommand>,
    pub toasts: Vec<ToastRequest>,
    pub(super) tray_error: Option<(u64, String)>,
    pub(super) tray_hint_epoch: u64,
    pub(crate) last_spout_error: Option<String>,
    pub quitting: bool,
    pub(super) _critical: crate::scheduling::Critical,
}

/// Bitflag mask identifying which settings domains changed in a commit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SettingsSections(u64);

impl SettingsSections {
    pub const LOCALE: Self = Self(1 << 0);
    pub const SKIN: Self = Self(1 << 1);
    pub const SKIN_LOOK: Self = Self(1 << 2);
    pub const SKIN_PROFILE: Self = Self(1 << 3);
    pub const SKIN_WATCH: Self = Self(1 << 4);
    pub const EFFECTS_RETRY: Self = Self(1 << 5);
    pub const CHROME: Self = Self(1 << 6);
    pub const ZOOM: Self = Self(1 << 7);
    pub const ASSETS: Self = Self(1 << 8);
    pub const SOUND_DEVICE: Self = Self(1 << 9);
    pub const SOUND_PACK: Self = Self(1 << 10);
    pub const SOUND_LEVELS: Self = Self(1 << 11);
    pub const OVERLAY_WINDOW: Self = Self(1 << 12);
    pub const PERFORMANCE: Self = Self(1 << 13);
    pub const HOTKEYS: Self = Self(1 << 14);
    pub const INTEGRATIONS: Self = Self(1 << 15);
    pub const OBS: Self = Self(1 << 16);
    pub const OUTPUT: Self = Self(1 << 17);
    pub const PLUGINS: Self = Self(1 << 18);
    pub const SPEAKER: Self = Self(1 << 19);
    pub const INPUT_WINDOW: Self = Self(1 << 20);
    pub const SPEECH: Self = Self(1 << 21);
    pub const TTS_OFF: Self = Self(1 << 22);
    pub const CORE_CONFIG: Self = Self(1 << 23);
    pub const LYRICS: Self = Self(1 << 24);
    pub const REDUCED_MOTION: Self = Self(1 << 25);
    pub const OVERLAY_SKINS: Self = Self(1 << 26);
    pub const CUSTOM_OVERLAY_STRUCTURE: Self = Self(1 << 27);
    pub const INTERACTION: Self = Self(1 << 28);
    pub const SPEECH_STYLE_LIMITS: Self = Self(1 << 29);
    pub const INPUT_PRESENCE: Self = Self(1 << 30);
    pub const INPUT_MODE: Self = Self(1 << 31);
    pub const INPUT_EDGE_SNAP: Self = Self(1 << 32);
    pub const ONBOARDING_DONE: Self = Self(1 << 33);
    pub const ONBOARDING_STEP: Self = Self(1 << 34);
    pub const OVERLAY_LOCKED_NEWLY: Self = Self(1 << 35);
    pub const CUSTOM_OVERLAY_GEOMETRY: Self = Self(1 << 36);
    pub const SCRIPT: Self = Self(1 << 37);
    /// Some skin's profile changed: the windows drawn in another skin than
    /// the one in use prepare theirs again.
    pub const SKIN_PROFILES: Self = Self(1 << 38);

    pub fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn any(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn diff(prev: &Settings, next: &Settings) -> Self {
        let mut s = Self::default();
        if locale_of(prev) != locale_of(next) {
            s.insert(Self::LOCALE);
        }
        if prev.interaction != next.interaction {
            s.insert(Self::INTERACTION);
        }
        if prev.skin.id != next.skin.id {
            s.insert(Self::SKIN);
        }
        if prev.overlays.display.skin != next.overlays.display.skin
            || prev.overlays.display.template != next.overlays.display.template
            || prev.overlays.display.force_universal_template
                != next.overlays.display.force_universal_template
            || prev.overlays.display.template_params != next.overlays.display.template_params
            || prev.overlays.history.skin != next.overlays.history.skin
            || prev.overlays.history.template != next.overlays.history.template
            || prev.overlays.history.force_universal_template
                != next.overlays.history.force_universal_template
            || prev.overlays.history.template_params != next.overlays.history.template_params
            || prev.overlays.danmaku.skin != next.overlays.danmaku.skin
            || prev.overlays.danmaku.template != next.overlays.danmaku.template
            || prev.overlays.danmaku.force_universal_template
                != next.overlays.danmaku.force_universal_template
            || prev.overlays.danmaku.template_params != next.overlays.danmaku.template_params
            || prev.overlays.lyrics.skin != next.overlays.lyrics.skin
            || prev.overlays.lyrics.template != next.overlays.lyrics.template
            || prev.overlays.lyrics.force_universal_template
                != next.overlays.lyrics.force_universal_template
            || prev.overlays.lyrics.template_params != next.overlays.lyrics.template_params
        {
            s.insert(Self::OVERLAY_SKINS);
        }
        if prev.overlays.display != next.overlays.display
            || prev.overlays.history != next.overlays.history
            || prev.overlays.danmaku != next.overlays.danmaku
            || prev.overlays.lyrics != next.overlays.lyrics
        {
            s.insert(Self::OVERLAY_WINDOW);
        }
        if prev.input != next.input {
            s.insert(Self::INPUT_WINDOW);
        }
        let custom_structure_changed = prev.overlays.custom.len() != next.overlays.custom.len()
            || prev
                .overlays
                .custom
                .iter()
                .zip(&next.overlays.custom)
                .any(|(a, b)| {
                    a.id != b.id
                        || a.template != b.template
                        || a.overlay.skin != b.overlay.skin
                        || a.overlay.force_universal_template != b.overlay.force_universal_template
                        || a.overlay.template_params != b.overlay.template_params
                });
        if custom_structure_changed {
            s.insert(Self::CUSTOM_OVERLAY_STRUCTURE);
        }
        let custom_geometry_changed = next.overlays.custom.iter().any(|b| {
            prev.overlays
                .custom
                .iter()
                .find(|a| a.id == b.id)
                .is_some_and(|a| {
                    a.overlay.size != b.overlay.size
                        || a.overlay.visible != b.overlay.visible
                        || a.overlay.lock != b.overlay.lock
                        || a.overlay.always_on_top != b.overlay.always_on_top
                })
        });
        if custom_geometry_changed {
            s.insert(Self::CUSTOM_OVERLAY_GEOMETRY);
        }
        if prev.skin.personalizations.get(&next.skin.id)
            != next.skin.personalizations.get(&next.skin.id)
        {
            s.insert(Self::SKIN_PROFILE);
            s.insert(Self::SKIN_LOOK);
        }
        // Another skin's profile: a window drawn in that skin, or its own
        // text in any skin.
        if prev.skin.personalizations != next.skin.personalizations {
            s.insert(Self::OVERLAY_SKINS);
            s.insert(Self::SKIN_PROFILES);
        }
        if prev.skin.hot_reload != next.skin.hot_reload {
            s.insert(Self::SKIN_WATCH);
        }
        if !prev.skin.advanced_effects && next.skin.advanced_effects {
            s.insert(Self::EFFECTS_RETRY);
        }
        if prev.accessibility != next.accessibility {
            s.insert(Self::CHROME);
        }
        if prev.accessibility.ui_scale != next.accessibility.ui_scale
            || prev.accessibility.ui_scale_follows_system
                != next.accessibility.ui_scale_follows_system
        {
            s.insert(Self::ZOOM);
        }
        if prev.assets.sticker_dirs != next.assets.sticker_dirs {
            s.insert(Self::ASSETS);
        }
        if prev.assets.sticker_scale != next.assets.sticker_scale {
            s.insert(Self::OUTPUT);
        }
        if prev.sound.device != next.sound.device {
            s.insert(Self::SOUND_DEVICE);
        }
        if prev.sound.pack != next.sound.pack {
            s.insert(Self::SOUND_PACK);
        }
        if prev.sound.master != next.sound.master
            || prev.sound.typing_volume != next.sound.typing_volume
            || prev.sound.effects_volume != next.sound.effects_volume
            || prev.sound.ui_volume != next.sound.ui_volume
            || prev.sound.keystroke_volume != next.sound.keystroke_volume
            || prev.sound.prevent_overlap != next.sound.prevent_overlap
        {
            s.insert(Self::SOUND_LEVELS);
        }
        if prev.performance != next.performance {
            s.insert(Self::PERFORMANCE);
        }
        if prev.playback.reduced_motion != next.playback.reduced_motion {
            s.insert(Self::REDUCED_MOTION);
        }
        if prev.hotkeys != next.hotkeys
            || prev.general.characters != next.general.characters
            || prev.assets.phrases != next.assets.phrases
        {
            s.insert(Self::HOTKEYS);
        }
        if prev.integrations != next.integrations {
            s.insert(Self::INTEGRATIONS);
        }
        let custom_obs_changed = prev.overlays.custom.len() != next.overlays.custom.len()
            || prev
                .overlays
                .custom
                .iter()
                .zip(&next.overlays.custom)
                .any(|(a, b)| a.id != b.id)
            || prev.output.custom.len() != next.output.custom.len()
            || prev.output.custom.iter().any(|(id, a)| {
                next.output
                    .custom
                    .get(id)
                    .is_none_or(|b| a.obs_source != b.obs_source)
            });
        if prev.output.obs != next.output.obs
            || prev.output.display.obs_source != next.output.display.obs_source
            || prev.output.history.obs_source != next.output.history.obs_source
            || prev.output.danmaku.obs_source != next.output.danmaku.obs_source
            || prev.output.lyrics.obs_source != next.output.lyrics.obs_source
            || custom_obs_changed
        {
            s.insert(Self::OBS);
        }
        let custom_ids_changed = prev.overlays.custom.len() != next.overlays.custom.len()
            || prev
                .overlays
                .custom
                .iter()
                .zip(&next.overlays.custom)
                .any(|(a, b)| a.id != b.id);
        if prev.output != next.output
            || prev.history.chat.separate != next.history.chat.separate
            || prev.lyrics.enabled != next.lyrics.enabled
            || prev.overlays.lyrics.visible != next.overlays.lyrics.visible
            || custom_ids_changed
        {
            s.insert(Self::OUTPUT);
        }
        if prev.lyrics != next.lyrics {
            s.insert(Self::LYRICS);
        }
        if prev.enabled_plugins != next.enabled_plugins
            || prev.plugin_approvals != next.plugin_approvals
            || prev.disabled_packages != next.disabled_packages
        {
            s.insert(Self::PLUGINS);
        }
        if prev.general.active_character() != next.general.active_character() {
            s.insert(Self::SPEAKER);
        }
        if prev.tts.enabled && !next.tts.enabled {
            s.insert(Self::TTS_OFF);
        }
        if prev.speech.style.max_vocab_size != next.speech.style.max_vocab_size {
            s.insert(Self::SPEECH_STYLE_LIMITS);
        }
        if prev.speech != next.speech {
            s.insert(Self::SPEECH);
        }
        if prev.general.input_presence != next.general.input_presence {
            s.insert(Self::INPUT_PRESENCE);
        }
        if prev.general.input_mode != next.general.input_mode {
            s.insert(Self::INPUT_MODE);
        }
        if prev.general.script != next.general.script {
            s.insert(Self::SCRIPT);
        }
        if prev.general.input_edge_snap != next.general.input_edge_snap {
            s.insert(Self::INPUT_EDGE_SNAP);
        }
        if prev.general.onboarding_done != next.general.onboarding_done {
            s.insert(Self::ONBOARDING_DONE);
        }
        if prev.general.onboarding_step != next.general.onboarding_step {
            s.insert(Self::ONBOARDING_STEP);
        }
        if !prev.overlays.any_locked() && next.overlays.any_locked() {
            s.insert(Self::OVERLAY_LOCKED_NEWLY);
        }
        if prev.general.input_mode != next.general.input_mode
            || prev.general.input_presence != next.general.input_presence
            || prev.general.characters != next.general.characters
            || prev.general.character != next.general.character
            || prev.playback != next.playback
            || prev.sound.typing != next.sound.typing
            || prev.skin.advanced_effects != next.skin.advanced_effects
            || prev.history.max_items != next.history.max_items
            || prev.history.sync != next.history.sync
            || prev.history.chat.separate != next.history.chat.separate
            || prev.text_match != next.text_match
        {
            s.insert(Self::CORE_CONFIG);
        }
        s
    }
}

impl std::ops::BitOr for SettingsSections {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

/// Host synchronization domains dirtied by `App` state changes and flushed on
/// demand by `Host`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AppDirty(u8);

impl AppDirty {
    pub const NONE: Self = Self(0);
    pub const WINDOWS: Self = Self(1 << 0);
    pub const TRAY: Self = Self(1 << 1);
    pub const OUTPUTS: Self = Self(1 << 2);
    pub const DOC_ENV: Self = Self(1 << 3);
    pub const ALL: Self = Self(Self::WINDOWS.0 | Self::TRAY.0 | Self::OUTPUTS.0 | Self::DOC_ENV.0);

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn any(self, other: Self) -> bool {
        (self.0 & other.0) != 0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn take(&mut self) -> Self {
        let taken = *self;
        self.0 = 0;
        taken
    }
}

impl std::ops::BitOr for AppDirty {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for AppDirty {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

#[cfg(test)]
mod tests {
    use super::SettingsSections;
    use nanatype_settings::Settings;

    #[test]
    fn typing_toggle_updates_core_and_sound_pack_sets_sound_pack() {
        let prev = Settings::default();
        let mut next_typing = prev.clone();
        next_typing.sound.typing = !prev.sound.typing;
        let diff = SettingsSections::diff(&prev, &next_typing);
        assert!(diff.contains(SettingsSections::CORE_CONFIG));

        let mut next_pack = prev.clone();
        next_pack.sound.pack = Some(nanatype_settings::BUILTIN_SOUND_PACK_BUBBLE.into());
        let diff = SettingsSections::diff(&prev, &next_pack);
        assert!(diff.contains(SettingsSections::SOUND_PACK));

        let mut next_overlap = prev.clone();
        next_overlap.sound.prevent_overlap = !prev.sound.prevent_overlap;
        let diff = SettingsSections::diff(&prev, &next_overlap);
        assert!(diff.contains(SettingsSections::SOUND_LEVELS));
    }

    #[test]
    fn diff_covers_interaction_speech_limits_general_onboarding_lock_and_custom_output() {
        let prev = Settings::default();

        let mut next = prev.clone();
        next.interaction.vote_secs = 999;
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::INTERACTION));

        let mut next = prev.clone();
        next.speech.style.max_vocab_size = prev.speech.style.max_vocab_size.saturating_add(10);
        assert!(
            SettingsSections::diff(&prev, &next).contains(SettingsSections::SPEECH_STYLE_LIMITS)
        );

        let mut next = prev.clone();
        next.general.input_presence = nanatype_settings::InputPresence::Summon;
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::INPUT_PRESENCE));

        let mut next = prev.clone();
        next.general.input_mode = nanatype_settings::InputMode::Mirror;
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::INPUT_MODE));

        let mut next = prev.clone();
        next.general.script = true;
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::SCRIPT));

        let mut next = prev.clone();
        next.general.input_edge_snap = !prev.general.input_edge_snap;
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::INPUT_EDGE_SNAP));

        let mut next = prev.clone();
        next.general.onboarding_done = !prev.general.onboarding_done;
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::ONBOARDING_DONE));

        let mut next = prev.clone();
        next.general.onboarding_step = prev.general.onboarding_step.saturating_add(1);
        assert!(SettingsSections::diff(&prev, &next).contains(SettingsSections::ONBOARDING_STEP));

        let mut next = prev.clone();
        next.overlays.display.lock = nanatype_settings::Lock::Locked;
        let locked_diff = SettingsSections::diff(&prev, &next);
        assert!(locked_diff.contains(SettingsSections::OVERLAY_LOCKED_NEWLY));
        let stay_locked = SettingsSections::diff(&next, &next);
        assert!(!stay_locked.contains(SettingsSections::OVERLAY_LOCKED_NEWLY));

        let mut next = prev.clone();
        next.overlays
            .custom
            .push(nanatype_settings::SceneOverlayConfig {
                id: "scene-1".into(),
                ..Default::default()
            });
        next.output.custom.insert(
            "scene-1".into(),
            nanatype_settings::SpoutOutput {
                enabled: true,
                obs_source: "Scene1Capture".into(),
                ..Default::default()
            },
        );
        let custom_diff = SettingsSections::diff(&prev, &next);
        assert!(custom_diff.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));
        assert!(!custom_diff.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(custom_diff.contains(SettingsSections::OUTPUT));
        assert!(custom_diff.contains(SettingsSections::OBS));

        let mut geom_next = next.clone();
        geom_next.overlays.custom[0].overlay.size = Some([480.0, 200.0]);
        let geom_diff = SettingsSections::diff(&next, &geom_next);
        assert!(geom_diff.contains(SettingsSections::CUSTOM_OVERLAY_GEOMETRY));
        assert!(!geom_diff.contains(SettingsSections::CUSTOM_OVERLAY_STRUCTURE));

        // Non-CoreConfig settings edits must not trigger CORE_CONFIG.
        let mut next = prev.clone();
        next.general.close_action = nanatype_settings::CloseAction::Quit;
        next.history.show_avatar = !prev.history.show_avatar;
        next.tts.enabled = !prev.tts.enabled;
        next.overlays.display.template = Some(nanatype_template::TEMPLATE_SUBTITLE_LINE.into());
        assert!(!SettingsSections::diff(&prev, &next).contains(SettingsSections::CORE_CONFIG));
    }

    #[test]
    fn diff_fills_overlay_window_input_window_and_overlay_skins_symmetrically() {
        let prev = Settings::default();

        // Bit 12: OVERLAY_WINDOW for any standard overlay window change.
        let mut next = prev.clone();
        next.overlays.history.always_on_top = !prev.overlays.history.always_on_top;
        let diff = SettingsSections::diff(&prev, &next);
        assert!(diff.contains(SettingsSections::OVERLAY_WINDOW));
        assert!(!diff.contains(SettingsSections::OVERLAY_SKINS));

        // Bit 20: INPUT_WINDOW for input window state changes.
        let mut next = prev.clone();
        next.input.always_on_top = !prev.input.always_on_top;
        let diff = SettingsSections::diff(&prev, &next);
        assert!(diff.contains(SettingsSections::INPUT_WINDOW));

        // Bit 26: OVERLAY_SKINS across all 4 standard overlays' skin / template / params.
        for mutate in [
            (|s: &mut Settings| s.overlays.display.skin = Some("alt.skin".into()))
                as fn(&mut Settings),
            |s| s.overlays.history.skin = Some("alt.skin".into()),
            |s| s.overlays.danmaku.template = Some("tpl.custom".into()),
            |s| s.overlays.lyrics.force_universal_template = true,
            |s| {
                s.overlays
                    .display
                    .template_params
                    .insert("k".into(), nanatype_model::ParamValue::Bool(true));
            },
        ] {
            let mut next = prev.clone();
            mutate(&mut next);
            let diff = SettingsSections::diff(&prev, &next);
            assert!(
                diff.contains(SettingsSections::OVERLAY_SKINS),
                "expected OVERLAY_SKINS bit for standard overlay edit"
            );
            assert!(
                diff.contains(SettingsSections::OVERLAY_WINDOW),
                "expected OVERLAY_WINDOW bit alongside OVERLAY_SKINS"
            );
        }
    }
}
