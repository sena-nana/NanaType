//! Visual appearance, theme compilation, font scopes, and skin watch state.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use nana_ui::CompiledTheme;
use nanatype_skin::{LoadedSkin, PreparedSkin, SkinRegistry};

use crate::windows::{AppWindow, OverlayId};

pub struct PreparedOverlaySkin {
    pub skin: Arc<PreparedSkin>,
    pub urls: Arc<HashMap<String, String>>,
    pub default_overflow: nanatype_model::Overflow,
    pub _fonts: nana_ui::HostFontScope,
}

pub struct AppearanceState {
    pub(super) registry: SkinRegistry,
    pub(super) loaded: LoadedSkin,
    pub skin: Arc<PreparedSkin>,
    pub(crate) lyrics_skin: Arc<PreparedSkin>,
    pub(super) overlay_skins: HashMap<String, PreparedOverlaySkin>,
    pub theme: Arc<CompiledTheme>,
    pub(crate) output_theme: Arc<CompiledTheme>,
    pub system_dark: bool,
    pub system_high_contrast: bool,
    pub(super) fonts: nana_ui::HostFontScope,
    pub(super) builtin_fonts: crate::skin_fonts::BuiltinFontSet<nana_ui::HostFontScope>,
    pub(super) skin_families: [Option<String>; 3],
    pub(super) skin_latin_family: Option<String>,
    pub(super) skin_watch: Option<crate::services::watch::Watch>,
    pub(super) skin_reload: crate::services::watch::ReloadGate,
    /// The newest skin preview asked for; older ones are dropped when ready.
    pub(super) skin_preview_ticket: u64,
    pub(super) skin_reload_scan: bool,
    pub(super) prepared_skin_urls: Option<HashMap<String, String>>,
    /// Saved skin param warnings already shown in this session.
    pub(super) warned_skin_params: HashSet<String>,
    pub(super) export_target: Option<String>,
    /// The fonts imported into NanaType's font folder, registered for the
    /// life of the app whatever the skin.
    pub(super) user_fonts: nana_ui::HostFontScope,
    /// Each registered imported file and the families its faces name.
    pub(super) user_font_files:
        std::collections::BTreeMap<std::path::PathBuf, Vec<crate::fonts::Family>>,
    /// The installed families, once the startup scan reports them.
    pub(super) installed_fonts: Arc<Vec<crate::fonts::Family>>,
    /// Where the font being picked for import is used.
    pub(super) font_import_for: Option<crate::msg::FontImportFor>,
}

impl AppearanceState {
    pub fn editor_look(&self, sticker_scale: f32) -> crate::ui::rich::Look {
        let mut base = crate::ui::dialogue::Base::editor(&self.skin);
        base.sticker_scale = sticker_scale;
        base.look()
    }

    pub fn editor_rich(
        &self,
        doc: &nanatype_model::Document,
        sticker_scale: f32,
        urls: &HashMap<String, String>,
        locale: crate::i18n::Locale,
    ) -> nana_ui_core::RichText {
        let look = self.editor_look(sticker_scale);
        crate::ui::rich::to_rich(
            doc,
            &crate::ui::rich::Env {
                look: &look,
                urls,
                editor: true,
                locale,
            },
        )
    }
}

impl super::App {
    /// Tint ordinary windows' system title bars with the application chrome.
    pub fn tint_captions(&self) {
        if let Some(handle) = self.shell.windows.handle(&AppWindow::Settings) {
            crate::shell::tint_caption(handle, &self.appearance.theme);
        }
    }

    pub(super) fn refresh_skin_rows(&mut self) {
        self.appearance.skin_reload.invalidate();
        self.appearance.overlay_skins.clear();
        let previous = self.ui.media.skins.with_untracked(|rows| {
            rows.iter()
                .flat_map(|r| r.image_urls.values().cloned())
                .collect::<Vec<_>>()
        });
        let locale = self.ui.chrome.locale.get_untracked();
        let off = &self.settings.disabled_packages;
        self.ui
            .scene
            .external_templates
            .set_if_changed(Arc::new(self.appearance.registry.external_templates(off)));
        self.refresh_external_template_owners();
        let mut rows = crate::ui::skin_rows(&self.appearance.registry, locale);
        rows.retain(|r| !off.contains(&r.id));
        let rows = Arc::new(rows);
        self.ui.media.skins.set(Arc::clone(&rows));
        let preview_skins = rows.iter().filter_map(|row| row.skin.clone()).collect();
        let settings = self.settings.clone();
        let external = self.ui.scene.external_templates.get_untracked();
        let spawned = std::thread::Builder::new()
            .name("skin-picker-previews".into())
            .spawn(move || {
                for row in rows.iter() {
                    if row.error.is_none() && row.skin.is_some() {
                        let _ = crate::ui::settings::skin_grid::thumb(row);
                    }
                }
                crate::ui::scene::prewarm_global_skin_compat(preview_skins, settings, external);
            });
        if let Err(error) = spawned {
            nanatype_diag::report!(crate::diag::BACKGROUND_UNAVAILABLE; "skin-picker-previews: {error}");
        }
        crate::ui::retire_skin_urls(self.ui, previous);
        let mut packs = crate::services::sounds::builtin_sound_pack_rows(locale);
        let mut user_packs = crate::ui::sound_pack_rows(&self.appearance.registry, locale);
        user_packs.retain(|p| !off.contains(&p.id));
        packs.extend(user_packs);
        self.ui.media.sound_packs.set(Arc::new(packs));
        if self.sync_sound_pack() {
            self.apply_skin();
            self.load_sounds();
        }
        self.refresh_package_diagnostics();
    }

    pub(super) fn refresh_external_template_owners(&self) {
        let off = &self.settings.disabled_packages;
        let mut owners = std::collections::BTreeMap::new();
        for bundle in self.appearance.registry.template_packages() {
            if bundle.errors.is_empty() && !off.contains(&bundle.package_id) {
                for id in bundle.templates.keys() {
                    owners.insert(id.clone(), bundle.package_id.clone());
                }
            }
        }
        let packages = self.appearance.registry.packages();
        let is_script_pkg = |id: &str| {
            !off.iter().any(|d| d == id)
                && packages.iter().any(|(m, _)| {
                    m.meta.id == id
                        && m.capabilities
                            .contains(&nanatype_pkg::PackageCapability::Script)
                })
        };
        let mut register_skin_templates = |skin: &PreparedSkin| {
            let pkg_id = &skin.meta.id;
            if !skin.templates.is_empty() && is_script_pkg(pkg_id) {
                for (tmpl_id, spec) in &skin.templates {
                    owners.insert(tmpl_id.clone(), pkg_id.clone());
                    if let Some(over) = &spec.overrides {
                        owners.insert(over.clone(), pkg_id.clone());
                    }
                }
            }
        };
        let active_override = |id: &String| {
            OverlayId::BUILTINS
                .iter()
                .any(|ov| ov.skin_override(&self.settings) == Some(id.as_str()))
                || self
                    .settings
                    .overlays
                    .custom
                    .iter()
                    .any(|c| c.overlay.skin.as_deref() == Some(id.as_str()))
        };
        for (id, overlay) in &self.appearance.overlay_skins {
            if active_override(id) {
                register_skin_templates(&overlay.skin);
            }
        }
        register_skin_templates(&self.appearance.lyrics_skin);
        register_skin_templates(&self.appearance.skin);
        self.ui
            .scene
            .external_template_owners
            .set_if_changed(Arc::new(owners));
    }

    pub(super) fn refresh_package_diagnostics(&self) {
        let external = self.ui.scene.external_templates.get_untracked();
        let diags = crate::ui::scene::check_package_diagnostics(
            &self.appearance.registry,
            &self.appearance.skin,
            &self.settings,
            Some(&*external),
            self.ui.chrome.locale.get_untracked(),
        );
        self.ui.plugins.validation_diagnostics.set(Arc::new(diags));
    }

    pub(super) fn reload_skin(&mut self, from_scan: bool) {
        if !from_scan {
            self.request_skin_reload(false);
            return;
        }
        // A watcher/install already validated this scan. A manual switch must
        // re-read inactive authoring folders, which are not being watched.
        let result = self
            .appearance
            .registry
            .load_scanned(&self.settings.skin.id);
        self.apply_loaded_skin(result);
    }

    pub(super) fn apply_loaded_skin(
        &mut self,
        result: Result<LoadedSkin, Vec<nanatype_pkg::SkinDiagnostic>>,
    ) {
        let (loaded, fallback) = match result {
            Ok(loaded) => (loaded, None),
            // Invalid edits keep the author's last working skin.
            Err(errors) if self.settings.skin.id == self.appearance.loaded.skin.meta.id => {
                self.notice(
                    errors
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join("\n"),
                    true,
                );
                return;
            }
            Err(errors) => (
                self.appearance
                    .registry
                    .load(nanatype_skin::DEFAULT_SKIN)
                    .expect("built-in default loads"),
                Some(errors),
            ),
        };
        if let Some(errors) = fallback {
            let detail = errors.first().map(|d| d.to_string()).unwrap_or_default();
            let text = self.ui.tr(
                "skins-fallback",
                &[("id", self.settings.skin.id.as_str().into())],
            );
            self.notice(format!("{text}: {detail}"), true);
        }
        let changed_files = loaded.skin.meta.id != self.appearance.loaded.skin.meta.id
            || loaded.skin.sounds != self.appearance.loaded.skin.sounds;
        self.appearance.loaded = loaded;
        self.register_fonts();
        self.apply_skin();
        self.apply_saved_sizes();
        if changed_files {
            self.load_sounds();
        }
        self.refresh_assets();
        self.refresh_watches();
    }

    pub(super) fn scan_skins(&mut self, ticket: u64) {
        let mut registry = self.appearance.registry.clone();
        let scanned = self.appearance.skin_reload_scan;
        let id = self.settings.skin.id.clone();
        if let Err(error) = crate::bg::try_background("skin-scan", &self.ctx, move || {
            let result = crate::bg::caught("Skin scan worker failed", || {
                if scanned {
                    registry.rescan();
                }
                let loaded = if scanned {
                    registry.load_scanned(&id)
                } else {
                    registry.load(&id)
                };
                let image_urls = loaded
                    .as_ref()
                    .ok()
                    .map(|skin| crate::assets::skin_preview_urls(&skin.skin, &*skin.files));
                Box::new(crate::services::watch::PreparedSkins {
                    registry,
                    loaded,
                    scanned,
                    image_urls,
                })
            });
            crate::msg::Msg::Skin(crate::msg::SkinMsg::ScanReady { ticket, result })
        }) {
            self.appearance.skin_reload.cancel();
            self.notice(error.to_string(), true);
        }
    }

    pub(super) fn request_skin_reload(&mut self, scan: bool) {
        self.appearance.skin_reload_scan |= scan;
        if let Some(ticket) = self.appearance.skin_reload.request() {
            self.scan_skins(ticket);
        }
    }

    /// Register the skin's packaged fonts, replacing the previous skin's.
    /// Built-in fonts (`builtin:`) are kept registered across skins that
    /// share them; a file named by several roles is registered once.
    pub(super) fn register_fonts(&mut self) {
        let (families, latin, errors) = register_skin_fonts(
            &self.appearance.loaded,
            self.settings
                .skin
                .personalizations
                .get(&self.settings.skin.id),
            &mut self.appearance.fonts,
            &mut self.appearance.builtin_fonts,
        );
        self.appearance.skin_families = families;
        self.appearance.skin_latin_family = latin;
        for e in errors {
            self.notice(e, true);
        }
    }

    pub(super) fn apply_skin(&mut self) {
        let (mut personalized, warnings) = crate::skin_theme::personalized_with_diagnostics(
            &self.appearance.loaded.skin,
            &self.settings,
            &self.settings.skin.id,
        );
        // Saved param values the skin now refuses: say so once per skin and
        // problem, and keep the stored values (a hot reload may fix them).
        for w in warnings {
            let key = format!("{}\n{w}", self.settings.skin.id);
            if self.appearance.warned_skin_params.insert(key) {
                self.notice(
                    format!(
                        "{}: {w}",
                        personalized.display_name(self.ui.chrome.locale.get_untracked().tag())
                    ),
                    false,
                );
            }
        }
        if let Some(pack) = &self.session.sound_pack {
            personalized.sounds =
                nanatype_pkg::sound_pack::layer(&personalized.sounds, &pack.sounds);
        }
        if let (Some(role), Some(family)) = (
            &mut personalized.fonts.latin,
            &self.appearance.skin_latin_family,
        ) {
            role.families.insert(0, family.clone());
        }
        let skin = Arc::new(crate::skin_theme::prepare(
            &personalized,
            &Default::default(),
            &self.appearance.skin_families,
            self.ui.chrome.locale.get_untracked().tag(),
        ));
        // Recording the first per-skin window size may establish an otherwise
        // identical profile. Geometry alone must not replace the playing text.
        if skin.as_ref() == self.appearance.skin.as_ref() {
            return;
        }
        self.appearance.skin = skin.clone();
        self.appearance.overlay_skins.clear();
        self.audio_bus_limits();

        self.ui.display.skin.set(skin.clone());
        let fx = self.session.core.handle(
            nanatype_core::Cmd::SetSkin(Box::new(crate::core_bridge::skin_capabilities(&skin))),
            crate::clock::now_ms(),
        );
        self.apply_effects(fx);
        self.sync_overlay_skins();
        self.refresh_external_template_owners();
        self.refresh_package_diagnostics();
        self.mark_dirty(super::shell::AppDirty::WINDOWS);
    }

    pub(super) fn resolve_overlay_skin(
        &mut self,
        skin_id: Option<&str>,
    ) -> (
        Arc<PreparedSkin>,
        Arc<HashMap<String, String>>,
        nanatype_model::Overflow,
    ) {
        let Some(override_id) = skin_id
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .filter(|id| !self.settings.disabled_packages.iter().any(|p| p == *id))
            .filter(|id| *id != self.settings.skin.id)
        else {
            return (
                self.appearance.skin.clone(),
                self.ui.display.asset_urls.get_untracked(),
                self.appearance.loaded.skin.dialogue.overflow,
            );
        };
        if let Some(cached) = self.appearance.overlay_skins.get(override_id) {
            return (
                cached.skin.clone(),
                cached.urls.clone(),
                cached.default_overflow,
            );
        }
        let Ok(loaded) = self.appearance.registry.load(override_id) else {
            return (
                self.appearance.skin.clone(),
                self.ui.display.asset_urls.get_untracked(),
                self.appearance.loaded.skin.dialogue.overflow,
            );
        };
        let mut fonts = nana_ui::HostFontScope::new();
        let (families, latin, _) = register_skin_fonts(
            &loaded,
            self.settings.skin.personalizations.get(override_id),
            &mut fonts,
            &mut self.appearance.builtin_fonts,
        );
        let (mut personalized, _) = crate::skin_theme::personalized_with_diagnostics(
            &loaded.skin,
            &self.settings,
            override_id,
        );
        if let (Some(role), Some(family)) = (&mut personalized.fonts.latin, &latin) {
            role.families.insert(0, family.clone());
        }
        let skin = Arc::new(crate::skin_theme::prepare(
            &personalized,
            &Default::default(),
            &families,
            self.ui.chrome.locale.get_untracked().tag(),
        ));
        let mut urls = (*self.ui.display.asset_urls.get_untracked()).clone();
        urls.retain(|k, _| !k.starts_with("skin:"));
        urls.extend(crate::assets::skin_preview_urls(
            &loaded.skin,
            &*loaded.files,
        ));
        let urls = Arc::new(urls);
        let default_overflow = loaded.skin.dialogue.overflow;
        self.appearance.overlay_skins.insert(
            override_id.to_owned(),
            PreparedOverlaySkin {
                skin: skin.clone(),
                urls: urls.clone(),
                default_overflow,
                _fonts: fonts,
            },
        );
        (skin, urls, default_overflow)
    }

    pub(super) fn sync_overlay_skins(&mut self) {
        let all_overlays = OverlayId::all_in(&self.settings);
        self.ui
            .scene
            .runtimes
            .with_untracked(|r| r.retain_valid(&all_overlays));
        let mut map = HashMap::new();
        let single_line = self
            .settings
            .lyrics
            .single_line
            .resolve(self.settings.skin.single_line);
        let global_single = self.settings.skin.single_line;
        let overflow_override = self.settings.skin.overrides.overflow;

        for overlay in all_overlays {
            let override_id = overlay.skin_override(&self.settings).map(str::to_owned);
            if overlay == OverlayId::Lyrics {
                let (base_skin, base_urls, default_overflow) =
                    self.resolve_overlay_skin(override_id.as_deref());
                let skin = resolve_lyrics_overflow_skin(
                    base_skin,
                    global_single,
                    single_line,
                    overflow_override,
                    default_overflow,
                );
                if skin.as_ref() != self.appearance.lyrics_skin.as_ref() {
                    self.appearance.lyrics_skin = skin.clone();
                    self.ui.lyrics.skin.set(skin.clone());
                }
                self.ui.lyrics.urls.set_if_changed(base_urls.clone());
                if override_id.is_some() || skin.as_ref() != self.appearance.skin.as_ref() {
                    map.insert(overlay, (skin, base_urls));
                }
            } else if let Some(id) = override_id {
                let (skin, urls, _) = self.resolve_overlay_skin(Some(&id));
                map.insert(overlay, (skin, urls));
            }
        }
        self.ui.scene.overlay_skins.set(Arc::new(map));
        self.mark_dirty(super::shell::AppDirty::WINDOWS);
    }

    /// How much `win` zooms its content now ([`crate::windows::zoom`]).
    pub fn zoom(&self, win: &AppWindow) -> f32 {
        crate::windows::zoom(
            win,
            &self.settings,
            self.ui.settings_ui.system_text_scale.get_untracked(),
        )
    }

    /// Zoom `win`'s content to the UI scale, and give it the minimum size
    /// that zoom needs (a smaller window grows to it at once). Broadcast
    /// windows are left alone.
    pub fn apply_zoom(&mut self, win: &AppWindow) {
        let zoom = self.zoom(win);
        let Some(minimum) = crate::windows::minimum_size(win, zoom) else {
            return;
        };
        let Some(id) = self.shell.windows.window_id(win) else {
            return;
        };
        self.shell
            .commands
            .push(nana_ui_platform::host::WindowCommand::SetContentZoom { id, zoom });
        self.shell
            .commands
            .push(nana_ui_platform::host::WindowCommand::SetSizeLimits {
                id,
                minimum: Some(minimum),
                maximum: None,
            });
        self.mark_dirty(super::shell::AppDirty::WINDOWS);
    }

    /// [`Self::apply_zoom`] for every window that is open.
    pub fn apply_zoom_all(&mut self) {
        for win in AppWindow::FIXED {
            if self.shell.windows.is_open(&win) {
                self.apply_zoom(&win);
            }
        }
    }

    pub(super) fn apply_saved_sizes(&mut self) {
        let cmds = self.ui.scene.external_templates.with_untracked(|ext| {
            self.ui.scene.overlay_skins.with_untracked(|overlay_skins| {
                saved_overlay_size_commands(
                    &self.shell.windows,
                    &self.appearance.skin,
                    ext,
                    overlay_skins,
                    &self.settings,
                )
            })
        });
        if !cmds.is_empty() {
            self.shell.commands.extend(cmds);
            self.mark_dirty(super::shell::AppDirty::WINDOWS);
        }
    }

    /// Refresh operator chrome without reloading assets or changing content boxes.
    pub fn refresh_theme(&mut self) {
        let chrome = crate::ui::kit::theme::Chrome::of(
            &self.settings,
            self.appearance.system_dark,
            self.appearance.system_high_contrast,
        );
        let (theme, output) = crate::ui::kit::theme::compile_both(chrome);
        self.appearance.theme = theme;
        self.appearance.output_theme = output;
        self.ui.chrome.chrome_dark.set(chrome.dark);
        self.ui.chrome.chrome_accent.set(chrome.accent);
        self.ui.chrome.chrome_contrast.set(chrome.high_contrast);
        self.tint_captions();
        self.mark_dirty(super::shell::AppDirty::DOC_ENV);
    }
}

pub(super) fn saved_overlay_size_commands(
    windows: &crate::windows::WindowManager,
    skin: &PreparedSkin,
    external: &std::collections::BTreeMap<String, nanatype_template::TemplateSpec>,
    overlay_skins: &crate::ui::stage::OverlaySkins,
    settings: &nanatype_settings::Settings,
) -> Vec<nana_ui_platform::host::WindowCommand> {
    saved_overlay_size_commands_with(
        |target| Some((windows.frame(target)?, windows.window_id(target)?)),
        skin,
        external,
        overlay_skins,
        settings,
    )
}

pub(super) fn saved_overlay_size_commands_with(
    mut lookup: impl FnMut(
        &AppWindow,
    ) -> Option<(nanatype_settings::Placement, nana_ui_platform::WindowId)>,
    skin: &PreparedSkin,
    external: &std::collections::BTreeMap<String, nanatype_template::TemplateSpec>,
    overlay_skins: &crate::ui::stage::OverlaySkins,
    settings: &nanatype_settings::Settings,
) -> Vec<nana_ui_platform::host::WindowCommand> {
    let mut cmds = Vec::new();
    for overlay in OverlayId::all_in(settings) {
        let target = AppWindow::Overlay(overlay.clone());
        if let Some((frame, id)) = lookup(&target) {
            let size = overlay.size_with_templates(skin, overlay_skins, external, settings);
            cmds.push(nana_ui_platform::host::WindowCommand::SetBounds {
                id,
                position: (frame.x as f32, frame.y as f32),
                size,
            });
        }
    }
    cmds
}

fn register_skin_fonts(
    loaded: &LoadedSkin,
    personalization: Option<&nanatype_settings::SkinPersonalization>,
    fonts: &mut nana_ui::HostFontScope,
    builtin_fonts: &mut crate::skin_fonts::BuiltinFontSet<nana_ui::HostFontScope>,
) -> ([Option<String>; 3], Option<String>, Vec<String>) {
    fonts.clear();
    let f = loaded.skin.fonts.clone();
    let files = loaded.files.clone();
    let roles = [&f.body, &f.name, &f.accent];
    let mut wanted: Vec<String> = roles
        .iter()
        .copied()
        .chain(f.latin.as_ref())
        .filter_map(|s| s.file.clone())
        .filter(|p| nanatype_skin::is_builtin_font(p))
        .collect();
    if let Some(p) = personalization {
        for family in [&p.display.font_family, &p.history.font_family]
            .into_iter()
            .flatten()
        {
            if let Some(font) = crate::ui::preview::builtin_font_by_family(family) {
                wanted.push(format!("builtin:{}", font.path));
            }
        }
    }
    let mut errors = builtin_fonts.sync(
        wanted.iter().map(String::as_str),
        nanatype_skin::builtin_font,
        crate::skin_fonts::register_with_nana_ui,
    );
    let mut families = [None, None, None, None];
    let mut packaged: HashMap<String, Option<String>> = HashMap::new();
    for (i, spec) in roles.into_iter().chain(f.latin.as_ref()).enumerate() {
        let Some(file) = &spec.file else {
            continue;
        };
        if nanatype_skin::is_builtin_font(file) {
            families[i] = builtin_fonts.family(file);
            continue;
        }
        if let Some(family) = packaged.get(file) {
            families[i] = family.clone();
            continue;
        }
        let family = match files.read(file) {
            Ok(bytes) => match fonts.add_bytes(bytes) {
                Ok(registration) => registration.families().first().cloned(),
                Err(e) => {
                    errors.push(format!("{file}: {e}"));
                    None
                }
            },
            Err(e) => {
                errors.push(e.to_string());
                None
            }
        };
        packaged.insert(file.clone(), family.clone());
        families[i] = family;
    }
    let latin = families[3].take();
    (
        [families[0].take(), families[1].take(), families[2].take()],
        latin,
        errors,
    )
}

fn resolve_lyrics_overflow_skin(
    base_skin: Arc<PreparedSkin>,
    global_single_line: bool,
    lyrics_single_line: bool,
    overflow_override: Option<nanatype_model::Overflow>,
    default_overflow: nanatype_model::Overflow,
) -> Arc<PreparedSkin> {
    if lyrics_single_line == global_single_line {
        return base_skin;
    }
    let mut next = (*base_skin).clone();
    next.dialogue.overflow = if lyrics_single_line {
        nanatype_model::Overflow::Ticker
    } else {
        overflow_override.unwrap_or(default_overflow)
    };
    Arc::new(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nanatype_model::Overflow;

    #[test]
    fn lyrics_overflow_fallback_uses_override_skin_default_overflow() {
        let mut override_skin = PreparedSkin::default();
        override_skin.dialogue.overflow = Overflow::Ticker;
        let base_skin = Arc::new(override_skin);

        // Global single_line=true forced Ticker on base_skin, while lyrics wants multi-line
        // and the override skin's own default_overflow is Scroll (not main skin's Wrap).
        let resolved =
            resolve_lyrics_overflow_skin(base_skin.clone(), true, false, None, Overflow::Scroll);
        assert_eq!(resolved.dialogue.overflow, Overflow::Scroll);

        // Explicit user overflow override still takes precedence over default_overflow.
        let with_user_override = resolve_lyrics_overflow_skin(
            base_skin.clone(),
            true,
            false,
            Some(Overflow::Page),
            Overflow::Scroll,
        );
        assert_eq!(with_user_override.dialogue.overflow, Overflow::Page);

        // When lyrics wants single_line=true while global is false, it resolves to Ticker.
        let forced_ticker = resolve_lyrics_overflow_skin(
            base_skin,
            false,
            true,
            Some(Overflow::Page),
            Overflow::Scroll,
        );
        assert_eq!(forced_ticker.dialogue.overflow, Overflow::Ticker);
    }
}
