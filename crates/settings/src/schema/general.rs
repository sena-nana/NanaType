use nanatype_model::Rgba8;
use serde::{Deserialize, Serialize};

use super::{CharacterSetup, Hotkey, clamp_f32, set_if, trim_take};

/// Most characters kept.
pub const MAX_CHARACTERS: usize = 32;
/// How many steps the first-run guide has.
pub const ONBOARDING_STEPS: u8 = 5;
/// The smallest and largest UI scale, in percent, and its step.
pub const UI_SCALE: (u32, u32, u32) = (80, 200, 10);
/// Heights [`AssetSettings::sticker_scale`] keeps, in line heights.
pub const STICKER_SCALE: (f32, f32) = (0.8, 2.0);
/// Opacity bounds of the main input window.
pub const INPUT_OPACITY: (f32, f32) = (0.2, 1.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseAction {
    #[default]
    Ask,
    MinimizeToTray,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputPresence {
    /// The input window stays open.
    #[default]
    Resident,
    /// Hidden until the summon hotkey; sending or Esc hides it again.
    Summon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    /// Compose, then send to play with the typewriter.
    #[default]
    // Script used to be a third mode; it is now [`General::script`], which
    // the settings file is moved over to on load (`migrate_legacy`).
    #[serde(alias = "script")]
    Compose,
    /// The display mirrors the draft as it is typed.
    Mirror,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChromeMode {
    /// Application chrome follows the OS, independently of the skin.
    #[default]
    System,
    Light,
    Dark,
}

/// Accent colour palette of the application's own windows (never the skins).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChromeAccent {
    /// Lively clear azure blue.
    #[default]
    Blue,
    /// Lively sakura / rose pink.
    Pink,
}

/// High contrast for the application's own windows (never the skins).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContrastMode {
    /// On while the system asks for high contrast (where it reports it).
    #[default]
    System,
    Off,
    On,
}

/// How the application's own windows read: settings, the input window and
/// the editor. Nothing here reaches the display or history output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilitySettings {
    pub chrome: ChromeMode,
    pub accent: ChromeAccent,
    pub contrast: ContrastMode,
    /// Everything the windows draw, in percent of its size, on top of the
    /// system's display scale ([`UI_SCALE`]).
    pub ui_scale: u32,
    /// Take the system's text size instead of [`Self::ui_scale`], where the
    /// system has one (Windows).
    pub ui_scale_follows_system: bool,
}

impl Default for AccessibilitySettings {
    fn default() -> Self {
        Self {
            chrome: ChromeMode::System,
            accent: ChromeAccent::Blue,
            contrast: ContrastMode::System,
            ui_scale: 100,
            ui_scale_follows_system: false,
        }
    }
}

impl AccessibilitySettings {
    /// [`Self::ui_scale`] as a factor.
    pub fn scale(&self) -> f32 {
        self.ui_scale as f32 / 100.0
    }

    /// The zoom of the app's own windows, given the system's text size
    /// (`None` where it has none).
    pub fn zoom(&self, system_text: Option<f32>) -> f32 {
        match system_text {
            Some(text) if self.ui_scale_follows_system => text,
            _ => self.scale(),
        }
    }

    /// Whether the chrome paints in high contrast, given the system's flag.
    pub fn high_contrast(&self, system: bool) -> bool {
        match self.contrast {
            ContrastMode::System => system,
            ContrastMode::Off => false,
            ContrastMode::On => true,
        }
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let (lo, hi, step) = UI_SCALE;
        let next = (self.ui_scale.clamp(lo, hi) + step / 2) / step * step;
        let mut dirty = false;
        set_if(&mut self.ui_scale, next, &mut dirty);
        dirty
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// A release the user chose not to be reminded of.
    pub skipped_version: Option<String>,
    /// The last automatic check, in Unix seconds.
    pub last_check: Option<u64>,
}

/// Logging (docs/logging.md). Read once at launch, before the window opens.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiagnosticsSettings {
    /// Keep every recorded event in the session log, not only warnings.
    pub verbose: bool,
    /// The newest crash snapshot already pointed out, in Unix seconds.
    pub crash_seen: u64,
}

/// GPU choice and scheduling preferences while a game or encoder competes
/// (Windows only).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSettings {
    /// Raise the process's GPU scheduling priority.
    pub gpu_high: bool,
    /// Raise the CPU priority of the threads a frame waits on.
    pub cpu_high: bool,
    /// Keep those threads on the performance cores.
    pub cpu_performance_cores: bool,
    /// The GPU to render on, by the name the renderer reports; `None` lets
    /// the renderer choose. Read once, at startup.
    pub gpu_adapter: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `None` follows the system language.
    pub locale: Option<String>,
    /// Who the lines are said by. Never empty: the last one stays.
    pub characters: Vec<Character>,
    /// Index of the character new lines are said by.
    pub character: usize,
    pub input_presence: InputPresence,
    pub input_mode: InputMode,
    /// Send a script line by line: the editor holds the next line, and each
    /// send loads the one after it. Works with either [`InputMode`]; while
    /// mirroring, a loaded line stays off screen until it is edited.
    pub script: bool,
    /// What happens when closing the main input window (`X`).
    pub close_action: CloseAction,
    /// Opacity of the summon hotkey's one-line quick input bar.
    pub quick_opacity: f32,
    /// Opacity of the main input window (`INPUT_OPACITY`).
    pub input_opacity: f32,
    /// Automatically snap the main input window to screen edges while dragging.
    pub input_edge_snap: bool,
    pub onboarding_done: bool,
    /// The first-run guide's step (0-based) when it was last left, so a
    /// guide closed halfway opens there again.
    pub onboarding_step: u8,
    /// Whether the one-time system-tray startup guide has already been shown.
    pub tray_hint_shown: bool,
    pub check_updates: bool,
    /// The one network proxy every download uses (updates, speech models,
    /// stickers, plugins): an `http://` or `socks5://` proxy, or a GitHub
    /// mirror prefix (`https://.../`), which only GitHub downloads use. Empty
    /// falls back to the environment and system proxy.
    pub proxy: String,
    /// The id of the character whose look is in use (see
    /// [`crate::CharacterSetup`]); `None` when it is nobody's.
    pub look: Option<String>,
    /// Legacy: the profile in use before looks moved to the characters.
    /// Read once by [`crate::migrate_profiles`], which clears it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            locale: None,
            characters: vec![Character {
                id: "c1".into(),
                own: true,
                ..Character::default()
            }],
            character: 0,
            input_presence: InputPresence::Resident,
            input_mode: InputMode::Compose,
            script: false,
            close_action: CloseAction::default(),
            quick_opacity: 1.0,
            input_opacity: 1.0,
            input_edge_snap: true,
            onboarding_done: false,
            onboarding_step: 0,
            tray_hint_shown: false,
            check_updates: true,
            proxy: String::new(),
            look: Some("c1".into()),
            profile: None,
        }
    }
}

/// The active character (at `active`, else first, else default).
pub fn active_character(characters: &[Character], active: usize) -> Character {
    characters
        .get(active)
        .or(characters.first())
        .cloned()
        .unwrap_or_default()
}

/// Find a character by exact trimmed name, case-insensitive trimmed name, or 1-based `#n`/`n`.
pub fn character_named<'a>(characters: &'a [Character], key: &str) -> Option<&'a Character> {
    let key = key.trim();
    characters
        .iter()
        .find(|c| c.name.trim() == key)
        .or_else(|| {
            let lower = key.to_lowercase();
            characters
                .iter()
                .find(|c| c.name.trim().to_lowercase() == lower)
        })
        .or_else(|| {
            let n: usize = key.strip_prefix('#').unwrap_or(key).parse().ok()?;
            characters.get(n.checked_sub(1)?)
        })
}

/// `general.input_mode = "script"` from before script became its own
/// switch: compose with [`General::script`] on.
pub(crate) fn migrate_legacy(value: &mut serde_json::Value) {
    migrate_proxies(value);
    let Some(general) = value.get_mut("general").and_then(|g| g.as_object_mut()) else {
        return;
    };
    if general.get("input_mode").and_then(|m| m.as_str()) == Some("script") {
        general.insert("input_mode".into(), "compose".into());
        general.insert("script".into(), true.into());
    }
}

/// The separate proxies of Telegram (`assets.telegram.proxy`), speech model
/// downloads (`speech.download_proxy`) and updates (`update.proxy`) became
/// [`General::proxy`]. The first one set moves over, Telegram's first since it
/// was always a real proxy, which also reaches GitHub; the old keys go away.
fn migrate_proxies(value: &mut serde_json::Value) {
    let Some(root) = value.as_object_mut() else {
        return;
    };
    let mut first = None;
    for (section, key) in [
        ("assets", "telegram"),
        ("speech", "download_proxy"),
        ("update", "proxy"),
    ] {
        let Some(old) = root
            .get_mut(section)
            .and_then(|s| s.as_object_mut())
            .and_then(|s| s.remove(key))
        else {
            continue;
        };
        let text = match old {
            serde_json::Value::Object(t) => {
                t.get("proxy").and_then(|p| p.as_str()).map(str::to_owned)
            }
            serde_json::Value::String(s) => Some(s),
            _ => None,
        };
        if first.is_none() {
            first = text.filter(|t| !t.trim().is_empty());
        }
    }
    let Some(first) = first else {
        return;
    };
    let general = root
        .entry("general")
        .or_insert_with(|| serde_json::Value::Object(Default::default()));
    if let Some(general) = general.as_object_mut()
        && general
            .get("proxy")
            .and_then(|p| p.as_str())
            .is_none_or(|p| p.trim().is_empty())
    {
        general.insert("proxy".into(), first.into());
    }
}

impl General {
    /// The character new lines are said by.
    pub fn active_character(&self) -> Character {
        active_character(&self.characters, self.character)
    }

    /// The character a line's `speaker` names: by name (exactly, then
    /// ignoring case), else by its number in the list from 1.
    pub fn character_named(&self, key: &str) -> Option<&Character> {
        character_named(&self.characters, key)
    }

    /// Remove character `i`, keeping the last one and the active choice.
    pub fn remove_character(&mut self, i: usize) {
        if self.characters.len() <= 1 || i >= self.characters.len() {
            return;
        }
        self.characters.remove(i);
        if self.character > i || self.character >= self.characters.len() {
            self.character = self.character.saturating_sub(1);
        }
    }

    /// Move character `i` by `step` places; the active one moves with it.
    pub fn move_character(&mut self, i: usize, step: i32) {
        let n = self.characters.len();
        let j = i as i64 + i64::from(step);
        if i >= n || j < 0 || j as usize >= n {
            return;
        }
        let j = j as usize;
        self.characters.swap(i, j);
        if self.character == i {
            self.character = j;
        } else if self.character == j {
            self.character = i;
        }
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        clamp_f32(
            &mut self.quick_opacity,
            1.0,
            INPUT_OPACITY.0,
            INPUT_OPACITY.1,
            &mut dirty,
        );
        clamp_f32(
            &mut self.input_opacity,
            1.0,
            INPUT_OPACITY.0,
            INPUT_OPACITY.1,
            &mut dirty,
        );
        if self.onboarding_step >= ONBOARDING_STEPS {
            self.onboarding_step = 0;
            dirty = true;
        }
        trim_take(&mut self.proxy, 2048, &mut dirty);
        if self.characters.len() > MAX_CHARACTERS {
            self.characters.truncate(MAX_CHARACTERS);
            dirty = true;
        }
        if self.characters.is_empty() {
            self.characters.push(Character::default());
            dirty = true;
        }
        for character in &mut self.characters {
            let trimmed: String = character.name.chars().take(64).collect();
            if character.name != trimmed {
                character.name = trimmed;
                dirty = true;
            }
            super::sanitize_voice_id(&mut character.voice, &mut dirty);
        }
        if self.character >= self.characters.len() {
            self.character = 0;
            dirty = true;
        }
        dirty |= self.sanitize_characters();
        dirty
    }
}

/// A persona lines can be said by: the name on the plate and in the
/// history, with its own picture and name colour, and the look (skin and
/// settings) it brings when switched to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Character {
    /// Stable within the list (`c1`, `c2`…), for OBS scene rules; given by
    /// sanitizing.
    pub id: String,
    pub name: String,
    /// Avatar image for history rows (absolute path).
    pub avatar: Option<String>,
    /// Colour of the name on the name plate; `None` keeps the skin's.
    pub color: Option<Rgba8>,
    /// System-wide key that switches to this character.
    pub hotkey: Option<Hotkey>,
    /// The system voice its lines are read aloud with; `None` uses
    /// [`crate::TtsSettings::voice`].
    pub voice: Option<String>,
    /// Switching to it brings its own look; without one it keeps the look
    /// in use.
    pub own: bool,
    /// Its own look while another's is in use; `None` while its own is the
    /// one in use (the live sections) or it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub setup: Option<Box<CharacterSetup>>,
}

impl Character {
    /// Who a line said now by this character is from.
    pub fn speaker(&self) -> nanatype_model::Speaker {
        nanatype_model::Speaker {
            name: self.name.clone(),
            avatar: self.avatar.clone(),
            portrait: None,
            color: self.color,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuickPhrase {
    pub label: String,
    /// Markup inserted into the editor (or sent, when `send` is set).
    pub markup: String,
    #[serde(default)]
    pub send: bool,
    #[serde(default)]
    pub hotkey: Option<Hotkey>,
}

impl QuickPhrase {
    /// The markup inserted or sent for this phrase: `markup` when set,
    /// falling back to `label` if the user only filled in the name field.
    pub fn effective_markup(&self) -> &str {
        if self.markup.is_empty() {
            &self.label
        } else {
            &self.markup
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssetSettings {
    /// Folders whose images become sticker libraries (folder name = library).
    pub sticker_dirs: Vec<String>,
    /// How tall stickers are drawn, as a multiple of the text's line height
    /// (within [`STICKER_SCALE`]).
    pub sticker_scale: f32,
    pub phrases: Vec<QuickPhrase>,
}

impl Default for AssetSettings {
    fn default() -> Self {
        Self {
            sticker_dirs: Vec::new(),
            sticker_scale: 1.0,
            phrases: Vec::new(),
        }
    }
}

impl AssetSettings {
    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = false;
        clamp_f32(
            &mut self.sticker_scale,
            1.0,
            STICKER_SCALE.0,
            STICKER_SCALE.1,
            &mut dirty,
        );
        dirty
    }
}

/// Most auto-match rules kept; more are dropped.
pub const MAX_MATCH_RULES: usize = 200;
/// Longest a rule's pattern can be, in bytes.
pub const MAX_MATCH_PATTERN_BYTES: usize = 64 * 1024;
/// Longest a rule's look (its markup tags) can be, in characters.
pub const MAX_MATCH_LOOK_CHARS: usize = 512;

/// One auto-match rule: text a regular expression finds takes a look, and
/// can be pointed out while typing (`nanatype_markup::rules`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MatchRule {
    pub enabled: bool,
    /// A regular expression; blank does nothing.
    pub pattern: String,
    pub ignore_case: bool,
    /// Opening markup tags dressing each match when sent, such as
    /// `[color=#e86a92][shake]`; blank for none.
    pub look: String,
    /// Point matches out in the input box while typing.
    pub alert: bool,
}

impl Default for MatchRule {
    fn default() -> Self {
        Self {
            enabled: true,
            pattern: String::new(),
            ignore_case: true,
            look: String::new(),
            alert: false,
        }
    }
}

/// Auto-match: rules that style or point out text as it is typed and sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextMatchSettings {
    /// Every rule at once.
    pub enabled: bool,
    pub rules: Vec<MatchRule>,
    /// Before rules: the sensitive-word alert's switch, list and symbol
    /// skipping. Read once and turned into a rule by `sanitize`.
    #[serde(skip_serializing)]
    alert: Option<bool>,
    #[serde(skip_serializing)]
    alert_words: Vec<String>,
    #[serde(skip_serializing)]
    skip_symbols: Option<bool>,
}

impl Default for TextMatchSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            rules: Vec::new(),
            alert: None,
            alert_words: Vec::new(),
            skip_symbols: None,
        }
    }
}

impl TextMatchSettings {
    /// The rules in effect: none while switched off, and only enabled ones.
    pub fn active_rules(&self) -> impl Iterator<Item = &MatchRule> {
        self.rules.iter().filter(move |r| self.enabled && r.enabled)
    }

    /// Turn an old sensitive-word list into alerting rules: the words as
    /// literal alternatives, ignoring case, English words whole.
    fn migrate_words(&mut self) -> bool {
        let words = std::mem::take(&mut self.alert_words);
        let alert = self.alert.take();
        let enabled = alert.unwrap_or(true);
        let had_skip_symbols = self.skip_symbols.is_some();
        let skip_symbols = self.skip_symbols.take().unwrap_or(true);
        let mut pattern = String::new();
        let mut migrated = Vec::new();
        for word in words.iter().map(|w| w.trim()).filter(|w| !w.is_empty()) {
            let mut alt = String::new();
            let ascii = word
                .chars()
                .all(|c| narrow_width(c).is_ascii_alphanumeric());
            if ascii {
                alt.push_str(r"\b");
            }
            for (i, c) in word.chars().enumerate() {
                if i > 0 && skip_symbols {
                    alt.push_str(r"[^\p{L}\p{N}]*");
                }
                push_migrated_char(c, &mut alt);
            }
            if ascii {
                alt.push_str(r"\b");
            }
            if !pattern.is_empty() && pattern.len() + alt.len() + 1 > MAX_MATCH_PATTERN_BYTES {
                migrated.push(std::mem::take(&mut pattern));
            }
            if !pattern.is_empty() {
                pattern.push('|');
            }
            pattern.push_str(&alt);
        }
        if !pattern.is_empty() {
            migrated.push(pattern);
        }
        let changed = !words.is_empty() || alert.is_some() || had_skip_symbols;
        self.rules
            .extend(migrated.into_iter().map(|pattern| MatchRule {
                enabled,
                pattern,
                ignore_case: true,
                look: String::new(),
                alert: true,
            }));
        changed
    }

    pub(crate) fn sanitize(&mut self) -> bool {
        let mut dirty = self.migrate_words();
        if self.rules.len() > MAX_MATCH_RULES {
            self.rules.truncate(MAX_MATCH_RULES);
            dirty = true;
        }
        for rule in &mut self.rules {
            if rule.pattern.len() > MAX_MATCH_PATTERN_BYTES {
                let mut end = MAX_MATCH_PATTERN_BYTES;
                while !rule.pattern.is_char_boundary(end) {
                    end -= 1;
                }
                rule.pattern.truncate(end);
                dirty = true;
            }
            if rule.look.chars().count() > MAX_MATCH_LOOK_CHARS {
                rule.look = rule.look.chars().take(MAX_MATCH_LOOK_CHARS).collect();
                dirty = true;
            }
        }
        dirty
    }
}

fn narrow_width(c: char) -> char {
    match c {
        '\u{3000}' => ' ',
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        _ => c,
    }
}

/// Write one old literal character so the migrated regex still folds case and
/// full-width ASCII, matching the pre-rules matcher's behaviour.
fn push_migrated_char(c: char, out: &mut String) {
    let narrow = narrow_width(c);
    if narrow.is_ascii_alphabetic() {
        let lower = narrow.to_ascii_lowercase();
        let upper = narrow.to_ascii_uppercase();
        let full_lower = char::from_u32(lower as u32 + 0xFEE0).unwrap_or(lower);
        let full_upper = char::from_u32(upper as u32 + 0xFEE0).unwrap_or(upper);
        out.push('[');
        out.push(lower);
        out.push(upper);
        out.push(full_lower);
        out.push(full_upper);
        out.push(']');
    } else if narrow.is_ascii_digit() {
        out.push('[');
        out.push(narrow);
        out.push(char::from_u32(narrow as u32 + 0xFEE0).unwrap_or(narrow));
        out.push(']');
    } else if narrow != c {
        out.push_str("(?:");
        escape_regex_into_char(c, out);
        out.push('|');
        escape_regex_into_char(narrow, out);
        out.push(')');
    } else {
        escape_regex_into_char(c, out);
    }
}

fn escape_regex_into_char(c: char, out: &mut String) {
    if r"\.+*?()|[]{}^$#&-~".contains(c) {
        out.push('\\');
    }
    out.push(c);
}
