//! External bridges, chat sources, OBS, plugins, and updates.

use nanatype_bridge::{AvatarConfig, BridgeHandle, LipSync, OscConfig, WsConfig};
use nanatype_settings::Settings;

use super::blive_feeds::BliveFeedManager;
use super::secret::LazySecret;
use crate::services::chat_assets::ChatAssets;
use crate::ui::{EditShared, LinkState, Ui};

const VTS_TOKEN_SECRET: &str = "vts-token";
const NANALIVE_TOKEN_SECRET: &str = "nanalive-token";

fn secret_name(sink: nanatype_bridge::Sink) -> Option<&'static str> {
    match sink {
        nanatype_bridge::Sink::Vts => Some(VTS_TOKEN_SECRET),
        nanatype_bridge::Sink::NanaLive => Some(NANALIVE_TOKEN_SECRET),
        nanatype_bridge::Sink::Osc | nanatype_bridge::Sink::WebSocket => None,
    }
}

fn load_or_migrate_token(
    config_dir: &std::path::Path,
    secret: &str,
    legacy: Option<&str>,
) -> Option<String> {
    let store = nanatype_platform::secrets::SecretStore::new(config_dir, secret);
    if let Ok(Some(bytes)) = store.load()
        && let Ok(text) = std::str::from_utf8(&bytes)
    {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let legacy = legacy.map(str::trim).filter(|s| !s.is_empty())?;
    let _ = store.save(legacy.as_bytes());
    Some(legacy.to_owned())
}

fn has_stored_token(config_dir: &std::path::Path, secret: &str) -> bool {
    let store = nanatype_platform::secrets::SecretStore::new(config_dir, secret);
    matches!(
        store.load(),
        Ok(Some(bytes)) if std::str::from_utf8(&bytes).is_ok_and(|s| !s.trim().is_empty())
    )
}

pub struct IntegrationsHub {
    pub(super) bridge: BridgeHandle,
    pub(super) twitch: nanatype_chat::twitch::TwitchHandle,
    pub(super) blive: BliveFeedManager,
    pub(super) obs: nanatype_bridge::obs::ObsHandle,
    pub(super) obs_password: LazySecret,
    #[cfg(feature = "updates")]
    pub(super) updater: crate::services::updater::Updater,
    #[cfg(feature = "updates")]
    pub(super) pending_update: super::update::Pending,
    pub(super) chat_assets: ChatAssets,
    pub(super) plugins: crate::plugins::Manager,
    pub(super) plugin_activation: crate::plugins::Activation,
}

impl IntegrationsHub {
    pub fn apply_bridge_settings(&mut self, settings: &Settings, ui: Ui) {
        let i = &settings.integrations;
        let lip_sync = |on: bool, param: &str, amp: f32| {
            (on && !param.trim().is_empty()).then(|| LipSync {
                param: param.trim().to_owned(),
                amp,
            })
        };
        let secret_dir = self.obs_password.dir();
        let vts_token = load_or_migrate_token(secret_dir, VTS_TOKEN_SECRET, i.vts.token.as_deref());
        self.bridge.set_vts(i.vts.enabled.then(|| AvatarConfig {
            port: i.vts.port,
            token: vts_token,
            expressions: i.vts.expressions.clone(),
            lip_sync: lip_sync(i.vts.lip_sync, &i.vts.mouth_param, i.vts.mouth_amp),
            reset: i.vts.reset_expressions,
        }));
        let n = &i.nanalive;
        let nanalive_token =
            load_or_migrate_token(secret_dir, NANALIVE_TOKEN_SECRET, n.token.as_deref());
        self.bridge.set_nanalive(n.enabled.then(|| AvatarConfig {
            port: n.port,
            token: nanalive_token,
            expressions: n.expressions.clone(),
            lip_sync: lip_sync(n.lip_sync, &n.mouth_param, n.mouth_amp),
            reset: n.reset_expressions,
        }));
        self.bridge.set_osc(i.osc.enabled.then(|| OscConfig {
            host: i.osc.host.clone(),
            port: i.osc.port,
            prefix: i.osc.prefix.clone(),
        }));
        self.bridge.set_ws(i.websocket.enabled.then_some(WsConfig {
            port: i.websocket.port,
        }));
        ui.status.links.edit(|links| {
            if !i.vts.enabled {
                links.vts = LinkState::Off;
            }
            if !n.enabled {
                links.nanalive = LinkState::Off;
            }
            if !i.osc.enabled {
                links.osc = LinkState::Off;
            }
            if !i.websocket.enabled {
                links.ws = LinkState::Off;
            }
        });
    }
}

impl super::App {
    pub(super) fn bridge_event(&mut self, event: &nanatype_core::Event) {
        use nanatype_bridge::BridgeEvent;
        use nanatype_core::Event;
        let out = match event {
            Event::LineStarted(line) => BridgeEvent::LineStart {
                id: line.id.0,
                text: line.doc.plain_text(),
                markup: nanatype_markup::serialize(&line.doc),
                speaker: line.speaker.name.clone(),
            },
            Event::LineFinished(id) => BridgeEvent::LineEnd { id: id.0 },
            Event::Expression { name, intensity } => BridgeEvent::Expression {
                name: name.clone(),
                intensity: *intensity,
            },
            Event::Portrait(v) => BridgeEvent::Portrait { variant: v.clone() },
            // Read aloud, the voice moves the mouth instead (`bridge_speaking`).
            Event::Speaking(_) if self.settings.tts.enabled => return,
            Event::Speaking(s) => BridgeEvent::Speaking { speaking: *s },
            Event::Shake { amp, ms } => BridgeEvent::Shake { amp: *amp, ms: *ms },
            Event::Vts(action) => BridgeEvent::Vts {
                action: action.clone(),
            },
            Event::LineSubmitted(_) | Event::LineRevealed(_) | Event::Queued { .. } => return,
        };
        if self.integrations.plugins.has_running() {
            // Plugins can draw into the streamed display slot: never hand
            // them the user's absolute file paths.
            let host_event = match (&out, event) {
                (
                    BridgeEvent::LineStart {
                        id, text, speaker, ..
                    },
                    Event::LineStarted(line),
                ) => Some(nanatype_plugins::HostEvent::LineStart {
                    id: *id,
                    text: text.clone(),
                    markup: nanatype_markup::serialize(&super::without_local_paths(&line.doc)),
                    speaker: speaker.clone(),
                }),
                _ => bridge_to_host_event(&out),
            };
            if let Some(host_event) = host_event {
                self.integrations.plugins.broadcast_event(&host_event);
            }
        }
        self.integrations.bridge.emit(out);
    }

    /// A voice started or stopped talking.
    pub(super) fn bridge_speaking(&mut self, speaking: bool) {
        let out = nanatype_bridge::BridgeEvent::Speaking { speaking };
        if self.integrations.plugins.has_running() {
            self.integrations
                .plugins
                .broadcast_event(&nanatype_plugins::HostEvent::Speaking { speaking });
        }
        self.integrations.bridge.emit(out);
    }

    fn clear_legacy_avatar_token(&mut self, sink: nanatype_bridge::Sink) {
        let mut next = self.settings.clone();
        let slot = match sink {
            nanatype_bridge::Sink::Vts => &mut next.integrations.vts.token,
            nanatype_bridge::Sink::NanaLive => &mut next.integrations.nanalive.token,
            _ => return,
        };
        if slot.take().is_some() {
            self.commit_settings(next);
        }
    }

    pub(super) fn bridge_status(&mut self, status: nanatype_bridge::BridgeStatus) {
        use nanatype_bridge::BridgeStatus;
        let locale = self.ui.locale.get_untracked();
        if let Some((sink, state)) = crate::ui::link_text::bridge(locale, &status) {
            self.ui.status.links.edit(|links| match sink {
                nanatype_bridge::Sink::Vts => links.vts = state,
                nanatype_bridge::Sink::NanaLive => links.nanalive = state,
                nanatype_bridge::Sink::Osc => links.osc = state,
                nanatype_bridge::Sink::WebSocket => links.ws = state,
            });
        }
        match status {
            BridgeStatus::Token(sink, token) => {
                if let Some(secret) = secret_name(sink) {
                    let store = nanatype_platform::secrets::SecretStore::new(
                        self.integrations.obs_password.dir(),
                        secret,
                    );
                    if store.save(token.trim().as_bytes()).is_ok() {
                        self.clear_legacy_avatar_token(sink);
                    }
                }
            }
            BridgeStatus::TokenRejected(sink) => {
                if let Some(secret) = secret_name(sink) {
                    let store = nanatype_platform::secrets::SecretStore::new(
                        self.integrations.obs_password.dir(),
                        secret,
                    );
                    let _ = store.clear();
                    self.clear_legacy_avatar_token(sink);
                }
            }
            BridgeStatus::Connected(sink) => {
                if let Some(secret) = secret_name(sink)
                    && has_stored_token(self.integrations.obs_password.dir(), secret)
                {
                    self.clear_legacy_avatar_token(sink);
                }
            }
            BridgeStatus::Hotkeys(sink, keys) => {
                let list = keys.into_iter().map(|k| (k.id, k.name)).collect();
                self.ui.status.links.edit(|links| match sink {
                    nanatype_bridge::Sink::NanaLive => links.nanalive_hotkeys = list,
                    _ => links.vts_hotkeys = list,
                });
            }
            _ => {}
        }
    }
}

fn bridge_to_host_event(
    event: &nanatype_bridge::BridgeEvent,
) -> Option<nanatype_plugins::HostEvent> {
    use nanatype_bridge::BridgeEvent;
    use nanatype_plugins::HostEvent;
    Some(match event {
        BridgeEvent::LineStart {
            id,
            text,
            markup,
            speaker,
        } => HostEvent::LineStart {
            id: *id,
            text: text.clone(),
            markup: markup.clone(),
            speaker: speaker.clone(),
        },
        BridgeEvent::LineEnd { id } => HostEvent::LineEnd { id: *id },
        BridgeEvent::Expression { name, intensity } => HostEvent::Expression {
            name: name.clone(),
            intensity: *intensity,
        },
        BridgeEvent::Portrait { variant } => HostEvent::Portrait {
            variant: variant.clone(),
        },
        BridgeEvent::Speaking { speaking } => HostEvent::Speaking {
            speaking: *speaking,
        },
        BridgeEvent::Shake { amp, ms } => HostEvent::Shake { amp: *amp, ms: *ms },
        BridgeEvent::Vts { action } => HostEvent::Vts {
            action: serde_json::to_value(action).ok()?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_avatar_token_migrates_into_secret_store_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load_or_migrate_token(dir.path(), VTS_TOKEN_SECRET, None),
            None
        );
        assert!(!has_stored_token(dir.path(), VTS_TOKEN_SECRET));

        assert_eq!(
            load_or_migrate_token(dir.path(), VTS_TOKEN_SECRET, Some("  vts-legacy  ")),
            Some("vts-legacy".to_owned())
        );
        assert!(has_stored_token(dir.path(), VTS_TOKEN_SECRET));

        // Subsequent loads use the secret store even without the legacy Settings field.
        assert_eq!(
            load_or_migrate_token(dir.path(), VTS_TOKEN_SECRET, Some("ignored-stale")),
            Some("vts-legacy".to_owned())
        );
        assert_eq!(
            load_or_migrate_token(dir.path(), VTS_TOKEN_SECRET, None),
            Some("vts-legacy".to_owned())
        );

        let store = nanatype_platform::secrets::SecretStore::new(dir.path(), VTS_TOKEN_SECRET);
        store.clear().unwrap();
        assert!(!has_stored_token(dir.path(), VTS_TOKEN_SECRET));
    }
}
