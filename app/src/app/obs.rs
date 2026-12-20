//! OBS link: the obs-websocket connection that sizes each Spout/Syphon
//! output to the bounding box OBS gives its source in the program scene.
//! Without OBS (off, unreachable, no source, no box) an output keeps its
//! fixed size.

use crate::msg::ObsMsg;
use crate::ui::EditShared;
use std::sync::Arc;

use nanatype_bridge::obs::{ObsConfig, ObsEvent, ObsItem, ObsScene, ObsStatus, ObsUpdate};
use nanatype_settings::{Settings, SpoutOutput, fit_output_size};

use crate::app::App;
use crate::services::spout_plugin::{self, State as SpoutPluginState};
use crate::ui::LinkState;
use crate::windows::OverlayId;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub status: ObsStatus,
    /// The program scene, while connected.
    pub scene: Option<Arc<ObsScene>>,
    /// Every scene's name, top first, while connected.
    pub scenes: Vec<String>,
    /// A password is kept in the secret store.
    pub password_saved: bool,
}

/// Where one output's size comes from, for its settings row.
#[derive(Debug, Clone, PartialEq)]
pub enum Sizing {
    /// OBS is not linked, or no source is chosen: the fixed size.
    Manual,
    /// OBS is not connected (yet): the fixed size meanwhile.
    Offline,
    /// The program scene does not hold the source.
    Missing { scene: String },
    /// The source has no bounding box; [`App::obs_fit_bounds`] gives it one.
    NoBounds { scene: String },
    /// Following the box; `size` is what is sent (`bounds` fitted to 1080p).
    Following { bounds: [f64; 2], size: [u32; 2] },
}

/// What `out` is sized by.
pub fn sizing(s: &Settings, state: &State, out: &SpoutOutput) -> Sizing {
    if !s.output.obs.enabled || out.obs_source.is_empty() {
        return Sizing::Manual;
    }
    let Some(scene) = state.scene.as_deref() else {
        return Sizing::Offline;
    };
    let Some(item) = scene.item(&out.obs_source) else {
        return Sizing::Missing {
            scene: scene.name.clone(),
        };
    };
    match item
        .transform
        .bounds
        .and_then(|b| Some((b, fit_output_size(b[0], b[1])?)))
    {
        Some((bounds, size)) => Sizing::Following { bounds, size },
        None => Sizing::NoBounds {
            scene: scene.name.clone(),
        },
    }
}

/// The sources a user can pick: capture sources first, then any other
/// input in the program scene (not groups or nested scenes).
pub fn candidates(scene: &ObsScene) -> Vec<&ObsItem> {
    let mut items: Vec<&ObsItem> = scene
        .items
        .iter()
        .filter(|i| !i.group && !i.kind.is_empty())
        .collect();
    items.sort_by_key(|i| !i.is_capture());
    items
}

/// The size a new bounding box takes: the source as OBS draws it now, else
/// what NanaType sends, else the window's size.
pub fn box_size(item: &ObsItem, out: &SpoutOutput, window: Option<[f32; 2]>) -> [u32; 2] {
    let [w, h] = item.transform.size;
    fit_output_size(w, h)
        .or_else(|| {
            out.size
                .and_then(|[w, h]| fit_output_size(w.into(), h.into()))
        })
        .or_else(|| window.and_then(|[w, h]| fit_output_size(w.into(), h.into())))
        .unwrap_or([1280, 720])
}

impl App {
    /// OBS went to `scene` (or was found there on connecting): switch to
    /// the character a rule gives it, unless it is the one in use.
    fn obs_scene_character(&mut self, scene: &str) {
        let Some(id) = self.settings.output.obs.character_for(scene) else {
            return;
        };
        let Some(i) = self.settings.general.character_index(id) else {
            return;
        };
        if i != self.settings.general.character {
            self.select_character(i);
        }
    }

    /// A line starts playing: with captions on, send its words as OBS's
    /// stream caption, read the way the voice would read them.
    pub(super) fn obs_caption(&mut self, doc: &nanatype_model::Document) {
        let obs = &self.settings.output.obs;
        if obs.enabled
            && obs.captions
            && let Some(text) = nanatype_tts::speakable(doc)
        {
            self.integrations.obs.send_caption(&text);
        }
    }

    pub(super) fn obs_msg(&mut self, msg: ObsMsg) {
        match msg {
            ObsMsg::Event(event) => self.obs_event(event),
            ObsMsg::Password(password) => {
                self.integrations.obs_password.set_async(&password);
                self.obs_configure();
                self.publish_obs_sizes();
            }
            ObsMsg::FitBounds(id) => self.obs_fit_bounds(id),
            ObsMsg::InstallSpoutPlugin => self.install_spout_plugin(),
            ObsMsg::SpoutPlugin(event) => self.spout_plugin_event(event),
        }
    }

    fn install_spout_plugin(&mut self) {
        if matches!(
            *self.ui.status.spout_plugin.get_untracked(),
            SpoutPluginState::Downloading { .. }
        ) {
            return;
        }
        self.ui
            .status
            .spout_plugin
            .set(Arc::new(SpoutPluginState::Downloading {
                done: 0,
                total: 0,
            }));
        let ctx = self.ctx.clone();
        spout_plugin::download(
            self.shell.paths.cache.join("obs-spout2"),
            &self.settings.general.proxy,
            move |e| ctx.dispatch(crate::msg::Msg::Obs(ObsMsg::SpoutPlugin(e))),
        );
    }

    fn spout_plugin_event(&mut self, event: spout_plugin::Event) {
        let state = match event {
            spout_plugin::Event::Progress { done, total } => {
                SpoutPluginState::Downloading { done, total }
            }
            spout_plugin::Event::Done(result) => {
                match result.and_then(|path| spout_plugin::launch(&path)) {
                    Ok(()) => SpoutPluginState::Launched,
                    Err(e) => {
                        nanatype_diag::report!(crate::diag::SPOUT_PLUGIN_FAILED; "{e}");
                        SpoutPluginState::Failed(e)
                    }
                }
            }
        };
        self.ui.status.spout_plugin.set(Arc::new(state));
    }

    fn obs_event(&mut self, event: ObsEvent) {
        if event.epoch != self.integrations.obs.epoch() {
            return;
        }
        match event.update {
            ObsUpdate::Status(status) => {
                let prev_error = self
                    .ui
                    .status
                    .links
                    .with_untracked(|l| matches!(l.obs, LinkState::Error(_)));
                let failed = matches!(
                    status,
                    ObsStatus::AuthFailed | ObsStatus::NeedsPassword | ObsStatus::Error(_)
                );
                self.ui.status.obs.edit(|s| s.status = status);
                let link = self.sync_obs_fanout(false, false);
                if failed
                    && !prev_error
                    && let LinkState::Error(text) = link
                {
                    self.notice(text, true);
                }
            }
            ObsUpdate::Scene(scene) => {
                let before = self
                    .ui
                    .status
                    .obs
                    .with_untracked(|s| s.scene.as_ref().map(|s| s.name.clone()));
                let now = scene.as_ref().map(|s| s.name.clone());
                self.ui.status.obs.edit(|s| s.scene = scene);
                if let Some(name) = now
                    && before.as_ref() != Some(&name)
                {
                    self.obs_scene_character(&name);
                }
                self.sync_obs_fanout(true, true);
            }
            ObsUpdate::Scenes(scenes) => self.ui.status.obs.edit(|s| s.scenes = scenes),
            ObsUpdate::Refused(comment) => {
                let text = self.ui.tr("obs-refused", &[("reason", comment.into())]);
                self.notice(text, true);
            }
        }
    }

    /// Connect, reconnect or stop after a settings change, and size the
    /// outputs from what is known. The caller publishes the settings.
    pub(super) fn obs_configure(&mut self) {
        let link = &self.settings.output.obs;
        let config = if link.enabled && !link.host.trim().is_empty() {
            // Only read the secret store once OBS is wanted, without blocking the UI thread.
            let Some(password) = self.integrations.obs_password.ensure_loaded() else {
                let saved = self.integrations.obs_password.held();
                self.ui.status.obs.edit(|s| {
                    s.password_saved = saved;
                    s.status = ObsStatus::Connecting;
                });
                self.sync_obs_fanout(true, false);
                return;
            };
            Some(ObsConfig {
                host: link.host.trim().to_owned(),
                port: link.port,
                password,
            })
        } else {
            None
        };
        let epoch = self.integrations.obs.epoch();
        let connecting = config.is_some();
        self.integrations.obs.set(config);
        let renewed = self.integrations.obs.epoch() != epoch;
        let saved = self.integrations.obs_password.held();
        self.ui.status.obs.edit(|s| {
            s.password_saved = saved;
            if renewed {
                s.scene = None;
                s.status = if connecting {
                    ObsStatus::Connecting
                } else {
                    ObsStatus::Off
                };
            }
        });
        self.sync_obs_fanout(true, false);
    }

    /// Consolidated OBS status/link/sizing/scene fan-out across `ui.status.links`,
    /// `RuntimeOutputSizes` (`stamp_obs_sizes` / `publish_obs_sizes`), and `sync_obs_scene`.
    fn sync_obs_fanout(&mut self, update_sizes: bool, publish_output_status: bool) -> LinkState {
        let link = self.obs_link_state();
        self.ui.status.links.edit(|s| s.obs = link.clone());
        if update_sizes {
            if publish_output_status {
                self.publish_obs_sizes();
            } else {
                self.stamp_obs_sizes();
            }
        }
        self.sync_obs_scene();
        link
    }

    /// Recompute each output's live OBS bounding-box size into `RuntimeOutputSizes`.
    /// Never mutates persisted `Settings`. Returns whether any output changed.
    fn stamp_obs_sizes(&mut self) -> bool {
        let state = self.ui.status.obs.get_untracked();
        let mut sizes = self.ui.status.runtime_output_sizes.get_untracked();
        let mut changed = false;
        let ids = OverlayId::all_in(&self.settings);
        let before = sizes.clone();
        sizes.retain_ids(&ids);
        if sizes != before {
            changed = true;
        }
        for id in &ids {
            let size =
                crate::output::settings_for(id, &self.settings).and_then(|out| {
                    match sizing(&self.settings, &state, out) {
                        Sizing::Following { size, .. } => Some(size),
                        _ => None,
                    }
                });
            if sizes.set(id, size) {
                changed = true;
            }
        }
        if changed {
            self.ui.status.runtime_output_sizes.set(sizes);
            self.mark_dirty(crate::app::AppDirty::OUTPUTS);
        }
        changed
    }

    /// [`App::stamp_obs_sizes`], then update live senders/status without cloning `Settings`.
    fn publish_obs_sizes(&mut self) {
        if self.stamp_obs_sizes() {
            self.refresh_output_status();
        }
    }

    /// Give the output's OBS source a bounding box at the size it is drawn.
    fn obs_fit_bounds(&mut self, id: OverlayId) {
        let state = self.ui.status.obs.get_untracked();
        let Some(out) = crate::output::settings_for(&id, &self.settings) else {
            return;
        };
        let Some(item) = state.scene.as_deref().and_then(|s| s.item(&out.obs_source)) else {
            return;
        };
        let window = id.window_config(&self.settings).and_then(|o| o.size);
        let size = box_size(item, out, window);
        self.integrations.obs.set_bounds(&out.obs_source, size);
    }

    fn obs_link_state(&self) -> LinkState {
        let locale = self.ui.chrome.locale.get_untracked();
        let state = self.ui.status.obs.get_untracked();
        let t = |key: &str| crate::ui::I18N.t_in(locale, key);
        match &state.status {
            ObsStatus::Off => LinkState::Off,
            ObsStatus::Connecting => LinkState::Connecting,
            ObsStatus::Connected => match &state.scene {
                Some(scene) => LinkState::Connected(crate::ui::I18N.tr_in(
                    locale,
                    "obs-status-connected",
                    &[("scene", scene.name.clone().into())],
                )),
                None => LinkState::Connecting,
            },
            ObsStatus::NeedsPassword => LinkState::Error(t("obs-status-needs-password")),
            ObsStatus::AuthFailed => LinkState::Error(t("obs-status-auth-failed")),
            ObsStatus::Error(nanatype_model::LinkFault::Refused) => {
                LinkState::Error(t("obs-status-refused"))
            }
            ObsStatus::Error(fault) => LinkState::Error(crate::ui::link_text::fault(locale, fault)),
        }
    }
}
