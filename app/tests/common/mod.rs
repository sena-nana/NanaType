//! Helpers shared by the integration tests: `mod common;` in each test file.
//! Each test binary uses a different subset, so unused items are expected.
#![allow(dead_code)]

use nana_ui::runtime::{DocumentId, RuntimeDocument, view::Mount};
use nana_ui_devtools::agent::{AccessibilityDumpNode, RuntimeAgentSession};
use nanatype::{
    clock,
    msg::{Msg, WindowMsg},
    ui::{InputPopupPanel, Ui},
};
use nanatype_skin::SkinRegistry;
use std::{sync::Arc, time::Duration};

/// The built-in skins, as this build loads them.
pub fn registry() -> SkinRegistry {
    SkinRegistry::new(None, env!("CARGO_PKG_VERSION"))
}

/// A built-in skin by id.
pub fn skin(id: &str) -> Arc<nanatype_skin::PreparedSkin> {
    registry().load(id).unwrap().skin
}

/// A skin with `manifest` as its `skin.toml` and `css` as its `skin.ntcss`.
pub fn styled_skin(
    manifest: &str,
    css: &str,
    files: &[(&'static str, &[u8])],
) -> nanatype_skin::PreparedSkin {
    fn leak(bytes: &[u8]) -> &'static [u8] {
        Box::leak(bytes.to_vec().into_boxed_slice())
    }
    let package =
        b"format = 1\nschema = 6\nid = 'test.styled'\nversion = '1.0.0'\ncapabilities = ['skin']\n";
    let mut all = vec![
        ("package.toml", leak(package)),
        ("skin.toml", leak(manifest.as_bytes())),
        ("skin.ntcss", leak(css.as_bytes())),
    ];
    all.extend(files.iter().map(|(path, bytes)| (*path, leak(bytes))));
    let loaded = nanatype_skin::load(
        Arc::new(nanatype_pkg::MemoryFiles::new(&all)),
        nanatype_pkg::SkinOrigin::Builtin,
        &(),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap_or_else(|errors| panic!("test skin loads: {errors:?}"));
    (*loaded.skin).clone()
}

/// Default settings with initial onboarding already marked done.
pub fn compact_settings() -> nanatype_settings::Settings {
    let mut settings = nanatype_settings::Settings::default();
    settings.general.onboarding_done = true;
    settings
}

/// Drain every pending program `Msg` dispatched from the mounted document.
pub fn take_msgs(session: &mut RuntimeAgentSession) -> Vec<Msg> {
    session
        .document_mut()
        .context_mut()
        .take_program_messages()
        .into_iter()
        .filter_map(|m| m.downcast::<Msg>().ok().map(|m| *m))
        .collect()
}

/// Find a node in the accessibility tree whose trailing `agent_path` segment equals `key`.
pub fn maybe_keyed(session: &RuntimeAgentSession, key: &str) -> Option<AccessibilityDumpNode> {
    session.accessibility_dump().into_iter().find(|n| {
        n.agent_path
            .as_deref()
            .is_some_and(|p| p.rsplit('/').next() == Some(key))
    })
}

/// Like [`maybe_keyed`], panicking when the node is absent.
pub fn keyed(session: &RuntimeAgentSession, key: &str) -> AccessibilityDumpNode {
    maybe_keyed(session, key).unwrap_or_else(|| panic!("missing keyed node: {key}"))
}

/// Flush layout/reactive updates and advance the presentation clock by one step.
pub fn settle(session: &mut RuntimeAgentSession) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static CLOCK: AtomicU64 = AtomicU64::new(1);
    session.flush().unwrap();
    let now = Duration::from_secs(CLOCK.fetch_add(1, Ordering::Relaxed));
    session.document_mut().context_mut().advance_animations(now);
    session.document_mut().sync_presentation_clock(now);
    session.flush().unwrap();
}

/// Hover `node`'s center, click it, flush follow-up frames, and [`settle`].
pub fn click_node(session: &mut RuntimeAgentSession, node: &AccessibilityDumpNode) {
    let b = &node.bounds;
    let (x, y) = (b.x + b.width / 2.0, b.y + b.height / 2.0);
    session
        .pointer_event(nana_ui::PointerPhase::Move, x, y, -1, 0)
        .unwrap();
    session.flush().unwrap();
    session.click_xy(x, y).unwrap();
    for _ in 0..3 {
        session.flush().unwrap();
    }
    settle(session);
}

/// Apply dispatched `Msg`s via [`apply_ui_msgs`], sync locale/skin signals, and [`settle`].
pub fn apply_edits_and_sync(
    ui: Ui,
    registry: &SkinRegistry,
    session: &mut RuntimeAgentSession,
) -> Vec<Msg> {
    let remaining = apply_ui_msgs(ui, take_msgs(session));
    let settings = ui.chrome.settings.get_untracked();
    let next_locale = settings
        .general
        .locale
        .as_deref()
        .and_then(nanatype::i18n::Locale::from_tag)
        .unwrap_or(nanatype::i18n::Locale::ZhCn);
    if ui.chrome.locale.get_untracked() != next_locale {
        ui.chrome.locale.set(next_locale);
        ui.media
            .skins
            .set(Arc::new(nanatype::ui::skin_rows(registry, next_locale)));
    }
    if let Ok(loaded) = registry.load(&settings.skin.id) {
        ui.display.skin.set(loaded.skin);
    }
    settle(session);
    remaining
}

/// The RGBA pixel at `(x, y)` of a tightly packed `width`-wide image.
pub fn pixel(data: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * width as usize + x as usize) * 4;
    data[i..i + 4].try_into().unwrap()
}

/// Builds a [`RuntimeAgentSession`] around one mounted view.
pub struct SessionBuilder {
    id: u64,
    dark: Option<bool>,
    scale: f32,
    locale: Option<nanatype::i18n::Locale>,
}

/// Document 1, without theme tokens, at scale 1, in NanaUI's own language.
pub fn session() -> SessionBuilder {
    SessionBuilder {
        id: 1,
        dark: None,
        scale: 1.0,
        locale: None,
    }
}

impl SessionBuilder {
    /// Installs the application theme tokens (light or dark).
    pub fn themed(mut self, dark: bool) -> Self {
        self.dark = Some(dark);
        self
    }

    pub fn id(mut self, id: u64) -> Self {
        self.id = id;
        self
    }

    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Puts the document in `locale` as the app does each window's.
    pub fn locale(mut self, locale: nanatype::i18n::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// Mounts `view` in a `width`×`height` logical window. Not yet flushed.
    pub fn mount<M: Mount>(
        self,
        width: u32,
        height: u32,
        view: impl FnOnce() -> M,
    ) -> RuntimeAgentSession {
        self.mount_output(width, height, view).0
    }

    /// Like [`Self::mount`], also returning what mounting `view` produced.
    pub fn mount_output<M: Mount>(
        self,
        width: u32,
        height: u32,
        view: impl FnOnce() -> M,
    ) -> (RuntimeAgentSession, M::Output) {
        let (doc, output) = self.build(view);
        (self.wrap(doc, width, height), output)
    }

    /// Like [`Self::mount`], with the view built at clock time `now` ms.
    pub fn mount_at<M: Mount>(
        self,
        now: u64,
        width: u32,
        height: u32,
        view: impl FnOnce() -> M,
    ) -> RuntimeAgentSession {
        let (doc, _) = clock::capture_at(now, || self.build(view));
        self.wrap(doc, width, height)
    }

    fn build<M: Mount>(&self, view: impl FnOnce() -> M) -> (RuntimeDocument, M::Output) {
        let id = DocumentId::new(self.id).unwrap();
        let mut doc = RuntimeDocument::new(id);
        if let Some(dark) = self.dark {
            doc.context_mut()
                .set_theme_tokens(nanatype::ui::kit::theme::compile(dark))
                .unwrap();
        }
        if let Some(locale) = self.locale {
            nanatype::apply_locale(doc.context_mut(), locale);
        }
        let output = doc.context_mut().mount_view_root(id, view).unwrap();
        (doc, output)
    }

    fn wrap(&self, doc: RuntimeDocument, width: u32, height: u32) -> RuntimeAgentSession {
        RuntimeAgentSession::new_scaled(doc, width, height, self.scale).unwrap()
    }
}

/// Captures one frame at `now` ms with the presentation clock at `elapsed`.
/// When `capture_env` names a directory, the frame is saved there as `name.png`.
pub fn frame(
    session: &mut RuntimeAgentSession,
    ui: Ui,
    now: u64,
    elapsed: u64,
    name: &str,
    capture_env: &str,
) -> Vec<u8> {
    ui.display.now.set(now);
    // Both clocks, as the host drives them: a transition that starts in this
    // frame starts now, not at zero.
    let elapsed = Duration::from_millis(elapsed);
    session
        .document_mut()
        .context_mut()
        .advance_animations(elapsed);
    session.document_mut().sync_presentation_clock(elapsed);
    clock::capture_at(now, || {
        let (size, rgba) = session.screenshot_rgba().unwrap();
        if let Ok(dir) = std::env::var(capture_env) {
            std::fs::create_dir_all(&dir).unwrap();
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("{name}.png")),
                &rgba,
                size.width,
                size.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        rgba
    })
}

/// Longest a healthy but slow machine may take over one picture: CI draws and
/// compiles in software. Only a real stall ever waits this long.
pub const RENDER_DEADLINE: Duration = Duration::from_secs(120);

/// Held by tests that draw hundreds of pictures. On CI they take turns, because
/// side by side they starve each other of the shader compiler and of the 15 s
/// NanaUI allows one paint; elsewhere they run in parallel.
pub fn render_turn() -> Option<std::sync::MutexGuard<'static, ()>> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    std::env::var_os("CI").map(|_| TURN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Render until a frame neither waits on nor was refused a shader compile.
/// Compiles turned away while other work held both compiler slots are retried
/// on the next frame, as the application's warming loop does; waiting only for
/// `pending == 0` would miss them when tests run in parallel.
pub fn settle_shaders(mut render: impl FnMut()) {
    use nanatype::ui::shader_effects::cache_stats;
    let started = std::time::Instant::now();
    loop {
        let refused = cache_stats().refused;
        render();
        while cache_stats().pending > 0 {
            assert!(
                started.elapsed() < RENDER_DEADLINE,
                "shader compilation stalled"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        if cache_stats().refused == refused {
            return;
        }
        assert!(
            started.elapsed() < RENDER_DEADLINE,
            "shader compiles kept being refused"
        );
    }
}

pub fn apply_test_settings_msg(
    settings: &mut nanatype_settings::Settings,
    msg: nanatype::msg::SettingsMsg,
) -> bool {
    use nanatype::msg::SettingsMsg;
    let before = settings.clone();
    match msg {
        SettingsMsg::ToggleOverlaysLock => {
            settings.overlays.toggle_lock();
        }
        SettingsMsg::SetOverlaysLockAll(locked) => {
            let lock = if locked {
                nanatype_settings::Lock::Locked
            } else {
                nanatype_settings::Lock::Interactive
            };
            for id in nanatype::windows::OverlayId::all_in(settings) {
                if let Some(w) = id.window_config_mut(settings) {
                    w.lock = lock;
                }
            }
        }
        SettingsMsg::SetSkin(id) => {
            settings.skin.id = id;
        }
        SettingsMsg::SetDisplaySingleLine(single) => {
            settings.overlays.display.template =
                single.then(|| nanatype_template::TEMPLATE_SUBTITLE_LINE.to_owned());
            settings.overlays.display.template_params.clear();
        }
        SettingsMsg::SetCharacterName { index, name } => {
            if let Some(c) = settings.general.characters.get_mut(index) {
                c.name = name;
            }
        }
        SettingsMsg::SetInputAlwaysOnTop(on_top) => {
            settings.input.always_on_top = on_top;
        }
        SettingsMsg::SetInputMode(mode) => {
            settings.general.input_mode = mode;
        }
        SettingsMsg::SetScript(on) => {
            settings.general.script = on;
        }
        SettingsMsg::SetInputPresence(p) => {
            settings.general.input_presence = p;
        }
        SettingsMsg::SetLocale(locale) => {
            settings.general.locale = locale;
        }
        SettingsMsg::SetCloseAction(action) => {
            settings.general.close_action = action;
        }
        SettingsMsg::SetOnboardingStep(step) => {
            settings.general.onboarding_step =
                step.min(nanatype_settings::ONBOARDING_STEPS.saturating_sub(1));
        }
        SettingsMsg::CompleteOnboarding => {
            settings.general.onboarding_done = true;
            settings.general.onboarding_step = 0;
        }
        SettingsMsg::RestartOnboarding => {
            settings.general.onboarding_done = false;
            settings.general.onboarding_step = 0;
            settings.overlays.display.visible = true;
        }
        SettingsMsg::SetOverlayVisible { target, visible } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.visible = visible;
            }
        }
        SettingsMsg::SetOverlayOnTop { target, on_top } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.always_on_top = on_top;
            }
        }
        SettingsMsg::SetOverlayVerticalText { target, vertical } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.vertical_text = vertical;
            }
        }
        SettingsMsg::SetOverlayLock { target, lock } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.lock = lock;
            }
        }
        SettingsMsg::SetOverlayForceUniversal { target, force } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.force_universal_template = force;
            }
        }
        SettingsMsg::SetOverlaySkin { target, skin } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.skin = skin;
            }
        }
        SettingsMsg::SetOverlayTemplate { target, template } => {
            if let Some(o) = target.overlay_settings_mut(settings) {
                o.template = template;
            }
            if let Some(w) = target.window_config_mut(settings) {
                w.template_params.clear();
            }
        }
        SettingsMsg::SetOverlayTemplateParams { target, params } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.template_params = params;
            }
        }
        SettingsMsg::SetOverlaySize { target, size } => {
            if let Some(o) = target.window_config_mut(settings) {
                o.size = size;
            }
        }
        SettingsMsg::ClearFloatingOverlaySizes => {
            for id in nanatype::windows::OverlayId::all_in(settings) {
                if let Some(w) = id.window_config_mut(settings) {
                    w.size = None;
                }
            }
        }
        SettingsMsg::AddCustomOverlay { template } => {
            let _ = settings.overlays.add_custom(&template);
        }
        SettingsMsg::RemoveCustomOverlay(cid) => {
            settings.overlays.custom.retain(|c| c.id != cid);
            settings.output.custom.remove(&cid);
        }
        SettingsMsg::SetOutputEnabled { target, enabled } => {
            if let Some(o) = target.output_mut(settings) {
                o.enabled = enabled;
            }
        }
        SettingsMsg::SetChatPanelStyle(style) => {
            settings.integrations.chat.panel_style = style;
        }
        SettingsMsg::SetHistoryArchiveChat(chat) => {
            settings.history.archive.chat = chat;
        }
        SettingsMsg::SetDanmakuSeparateAndVisible(visible) => {
            settings.history.chat.separate = visible;
            settings.overlays.danmaku.visible = visible;
        }
        _ => {}
    }
    settings.sanitize();
    *settings != before
}

/// Save what the Skins & components page changed, as the program does.
#[allow(dead_code)]
pub fn apply_look(
    settings: &mut nanatype_settings::Settings,
    pending: &nanatype::ui::preview::Pending,
) {
    pending.look.stage(settings);
    for (id, profile) in &pending.profiles {
        settings
            .skin
            .personalizations
            .insert(id.clone(), profile.clone());
    }
    settings.sanitize();
}

/// Apply UI-state messages (`SetInputPopup`, `SettingsTarget`,
/// `SettingsPlatform`, `Dock`, and `Settings`) emitted by Views in headless tests,
/// returning any non-`Settings` messages so callers can assert on them.
pub fn apply_ui_msgs(ui: Ui, msgs: Vec<Msg>) -> Vec<Msg> {
    let mut settings = (*ui.chrome.settings.get_untracked()).clone();
    let prev = settings.clone();
    let mut edited = false;
    let mut remaining = Vec::with_capacity(msgs.len());
    for msg in msgs {
        match msg {
            Msg::Settings(smsg) => {
                if apply_test_settings_msg(&mut settings, smsg) {
                    edited = true;
                }
            }
            other => {
                match &other {
                    Msg::Window(WindowMsg::SetInputPopup(panel)) => {
                        ui.input.popup.set_if_changed(*panel);
                    }
                    Msg::Window(WindowMsg::SettingsPlatform(platform)) => {
                        ui.settings_ui.platform_tab.set_if_changed(*platform);
                        ui.settings_ui.route.set(
                            nanatype::ui::settings::SettingsRoute::DanmakuHistory(
                                nanatype::ui::settings::DanmakuHistoryTab::Platforms,
                            ),
                        );
                        ui.settings_ui.advanced_open.set(false);
                        ui.input.playbook_open.set_if_changed(false);
                        ui.settings_ui.search.set(String::new());
                        ui.settings_ui.skins_library.set_if_changed(false);
                        ui.settings_ui.component_add.set_if_changed(false);
                        ui.settings_ui.component.set(None);
                    }
                    Msg::Window(WindowMsg::SettingsTarget { route, advanced }) => {
                        ui.settings_ui.route.set(*route);
                        ui.settings_ui.advanced_open.set(*advanced);
                        ui.input.playbook_open.set_if_changed(false);
                        ui.settings_ui.search.set(String::new());
                        ui.settings_ui.skins_library.set_if_changed(false);
                        ui.settings_ui.component_add.set_if_changed(false);
                        ui.settings_ui.component.set(None);
                    }
                    Msg::Window(WindowMsg::Dock(layout)) => {
                        ui.input.dock.set_if_changed(*layout);
                    }
                    Msg::Window(WindowMsg::RestartOnboarding) => {
                        ui.input.popup.set_if_changed(InputPopupPanel::None);
                        ui.onboarding.step.set_if_changed(0);
                        settings.general.onboarding_done = false;
                        settings.general.onboarding_step = 0;
                        settings.overlays.display.visible = true;
                        edited = true;
                    }
                    _ => {}
                }
                remaining.push(other);
            }
        }
    }
    if edited {
        settings.sanitize();
        if prev.general.onboarding_done != settings.general.onboarding_done {
            ui.onboarding
                .step
                .set_if_changed(settings.general.onboarding_step);
        }
        if prev.general.onboarding_step != settings.general.onboarding_step {
            ui.onboarding
                .step
                .set_if_changed(settings.general.onboarding_step);
        }
        ui.chrome.settings.set(Arc::new(settings));
    }
    remaining
}
