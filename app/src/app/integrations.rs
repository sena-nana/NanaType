//! External bridges, chat sources, OBS, plugins, and updates.

use nanatype_bridge::{AvatarConfig, BridgeHandle, LipSync, OscConfig, WsConfig};
use nanatype_settings::Settings;

use super::blive_feeds::BliveFeedManager;
use super::secret::LazySecret;
use crate::services::chat_assets::ChatAssets;
use crate::ui::{EditShared, LinkState, Ui};

pub struct IntegrationsHub {
    pub(super) bridge: BridgeHandle,
    pub(super) twitch: nanatype_twitch::TwitchHandle,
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
        self.bridge.set_vts(i.vts.enabled.then(|| AvatarConfig {
            port: i.vts.port,
            token: i.vts.token.clone(),
            expressions: i.vts.expressions.clone(),
            lip_sync: lip_sync(i.vts.lip_sync, &i.vts.mouth_param, i.vts.mouth_amp),
            reset: i.vts.reset_expressions,
        }));
        let n = &i.nanalive;
        self.bridge.set_nanalive(n.enabled.then(|| AvatarConfig {
            port: n.port,
            token: n.token.clone(),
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

    pub(super) fn bridge_status(&mut self, status: nanatype_bridge::BridgeStatus) {
        use nanatype_bridge::{BridgeStatus, Sink};
        let locale = self.ui.locale.get_untracked();
        if let Some((sink, state)) = crate::ui::link_text::bridge(locale, &status) {
            self.ui.status.links.edit(|links| match sink {
                Sink::Vts => links.vts = state,
                Sink::NanaLive => links.nanalive = state,
                Sink::Osc => links.osc = state,
                Sink::WebSocket => links.ws = state,
            });
        }
        match status {
            BridgeStatus::Token(Sink::Vts, token) => {
                let mut next = self.settings.clone();
                next.integrations.vts.token = Some(token);
                self.commit_settings(next);
            }
            BridgeStatus::Token(Sink::NanaLive, token) => {
                let mut next = self.settings.clone();
                next.integrations.nanalive.token = Some(token);
                self.commit_settings(next);
            }
            BridgeStatus::TokenRejected(Sink::Vts) => {
                let mut next = self.settings.clone();
                next.integrations.vts.token = None;
                self.commit_settings(next);
            }
            BridgeStatus::TokenRejected(Sink::NanaLive) => {
                let mut next = self.settings.clone();
                next.integrations.nanalive.token = None;
                self.commit_settings(next);
            }
            BridgeStatus::Hotkeys(sink, keys) => {
                let list = keys.into_iter().map(|k| (k.id, k.name)).collect();
                self.ui.status.links.edit(|links| match sink {
                    Sink::NanaLive => links.nanalive_hotkeys = list,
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
