//! The connection thread: join, keep alive, reconnect via [`PolledWsRunner`].

use std::sync::Arc;
use std::time::{Duration, Instant};

use nanatype_model::{LinkFault, unix_millis};
use nanatype_net::ReconnectLoop;
use nanatype_net::ws::{
    EpochWorker, Message, PolledState, PolledWs, PolledWsHandler, PolledWsRunner, StopSignal,
    WsConnect, WsConnectOptions, WsPoller, WsStep, fault_from_ws, format_ws_url, ws_connect,
    ws_connect_host,
};
use serde_json::Value;

use super::chat::ChatEvent;
use super::protocol::{self, FatalKind, HEARTBEAT_MESSAGE, Incoming, RoomKey};
use super::{comet, laplace};

/// blivechat sends a heartbeat every 10 s and drops clients silent for 15 s.
const HEARTBEAT_EVERY: Duration = Duration::from_secs(10);
/// No frame at all for this long means the connection is dead.
const SILENCE_LIMIT: Duration = Duration::from_secs(30);
/// The LAPLACE bridge only pings every 54 s, and answers ours.
const LAPLACE_PING_EVERY: Duration = Duration::from_secs(20);
const LAPLACE_SILENCE_LIMIT: Duration = Duration::from_secs(60);
/// 彗星号 answers each `ping` with `pong`.
const COMET_PING_EVERY: Duration = Duration::from_secs(10);
const COMET_SILENCE_LIMIT: Duration = Duration::from_secs(30);
const RETRY_AFTER: Duration = Duration::from_secs(3);
const RETRY_AFTER_FATAL: Duration = Duration::from_secs(30);

/// What to connect to on the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Join {
    /// A room on a blivechat server.
    Blivechat { room: RoomKey, tls: bool },
    /// The rooms the 彗星号 client at `host:port` listens to, on the
    /// platforms asked for.
    Comet(comet::Rooms),
    /// A LAPLACE Event Bridge's feed at `url` (`ws://` or `wss://`, with
    /// its token), from [`super::laplace::Link::url`].
    Laplace { url: String },
}

/// `host` and `port` are a blivechat server's or the 彗星号 client's; a
/// LAPLACE bridge is wholly named by its link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BliveConfig {
    pub host: String,
    pub port: u16,
    pub join: Join,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum BliveStatus {
    #[default]
    Off,
    Connecting,
    /// Joined the room.
    Connected,
    /// The connection failed or dropped; it is retried.
    Error(LinkFault),
    /// blivechat gave up on the room. An auth code error is not retried.
    Fatal(FatalKind, String),
}

/// What the connection reports.
#[derive(Debug, Clone, PartialEq)]
pub enum BliveUpdate {
    Status(BliveStatus),
    Chat(ChatEvent),
}

/// An update stamped with the configuration it belongs to; updates from an
/// older [`BliveHandle::epoch`] come from a connection already replaced.
#[derive(Debug, Clone, PartialEq)]
pub struct BliveEvent {
    pub epoch: u64,
    pub update: BliveUpdate,
}

/// Reports one update under the epoch of the thread that made it.
type EmitFn = Box<dyn Fn(BliveUpdate) + Send>;

/// Owns the connection thread. Dropping it (or `set(None)`) stops the thread.
pub struct BliveHandle {
    worker: EpochWorker<BliveConfig, BliveEvent, PolledState<()>>,
}

impl BliveHandle {
    pub fn new(deliver: impl Fn(BliveEvent) + Send + Sync + 'static) -> Self {
        Self {
            worker: EpochWorker::new(deliver),
        }
    }

    /// The current configuration's epoch.
    pub fn epoch(&self) -> u64 {
        self.worker.epoch()
    }

    /// Connect with `config`, reconnect after a change, or stop on `None`.
    pub fn set(&mut self, config: Option<BliveConfig>) {
        let stamp = |epoch, update| BliveEvent { epoch, update };
        let on_stop = |emit: &EmitFn| emit(BliveUpdate::Status(BliveStatus::Off));
        let Some(cfg) = config else {
            PolledWsRunner::stop_epoch(&mut self.worker, stamp, on_stop);
            return;
        };
        PolledWsRunner::spawn_epoch(
            &mut self.worker,
            Some(cfg),
            "nanatype-blive",
            ReconnectLoop::new(RETRY_AFTER, RETRY_AFTER_FATAL),
            stamp,
            on_stop,
            |cfg, stop, _waker, emit| ((), BliveHandler::new(cfg, stop, emit)),
        );
    }

    /// Join again with the same configuration (after an auth code error,
    /// which is not retried on its own).
    pub fn reconnect(&mut self) {
        if let Some(config) = self.worker.take_config() {
            self.set(Some(config));
        }
    }
}

/// Build the WebSocket URL for a blivechat server, omitting the default port
/// (`80` for `ws://`, `443` for `wss://`) so reverse proxies see standard
/// `Host` headers.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn blivechat_ws_url(host: &str, port: u16, tls: bool) -> String {
    format_ws_url(if tls { "wss" } else { "ws" }, host, port, "/api/chat")
}

/// Which protocol a connection's frames are in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Feed {
    Blivechat,
    Laplace,
    Comet(comet::Rooms),
}

struct BliveHandler {
    config: BliveConfig,
    feed_code: u64,
    feed: Feed,
    join: Option<String>,
    beat: Message,
    beat_every: Duration,
    silence: Duration,
    stop: Arc<StopSignal>,
    emit: EmitFn,
    last_sent: Instant,
    last_heard: Instant,
    override_delay: Option<Duration>,
    suppress_disconnect_error: bool,
}

impl BliveHandler {
    fn new(config: BliveConfig, stop: Arc<StopSignal>, emit: EmitFn) -> Self {
        let feed_code = super::diag::feed_code(&config.join);
        let (feed, join, beat, beat_every, silence) = match &config.join {
            Join::Blivechat { room, .. } => (
                Feed::Blivechat,
                Some(protocol::join_message(room)),
                Message::text(HEARTBEAT_MESSAGE),
                HEARTBEAT_EVERY,
                SILENCE_LIMIT,
            ),
            Join::Comet(rooms) => (
                Feed::Comet(*rooms),
                // A first ping at once: a quiet room still hears back.
                Some(comet::PING.into()),
                Message::text(comet::PING),
                COMET_PING_EVERY,
                COMET_SILENCE_LIMIT,
            ),
            Join::Laplace { .. } => (
                Feed::Laplace,
                None,
                Message::Ping(Default::default()),
                LAPLACE_PING_EVERY,
                LAPLACE_SILENCE_LIMIT,
            ),
        };
        let now = Instant::now();
        Self {
            config,
            feed_code,
            feed,
            join,
            beat,
            beat_every,
            silence,
            stop,
            emit,
            last_sent: now,
            last_heard: now,
            override_delay: None,
            suppress_disconnect_error: false,
        }
    }
}

impl PolledWsHandler for BliveHandler {
    fn connect(&mut self, poller: &mut WsPoller, _stop: &StopSignal) -> WsConnect {
        (self.emit)(BliveUpdate::Status(BliveStatus::Connecting));
        let opts = WsConnectOptions {
            handshake_timeout: Some(Duration::from_secs(10)),
            ..Default::default()
        };
        let socket = match &self.config.join {
            Join::Blivechat { tls, .. } => ws_connect_host(
                &self.config.host,
                self.config.port,
                "/api/chat",
                *tls,
                &opts,
            ),
            Join::Comet(_) => {
                ws_connect_host(&self.config.host, self.config.port, "/", false, &opts)
            }
            Join::Laplace { url } => ws_connect(url, &opts),
        };
        match socket {
            Ok(socket) => match poller.attach(socket) {
                Ok(polled) => WsConnect::Connected(Box::new(polled)),
                Err(e) => WsConnect::Retry(LinkFault::from_io(&e)),
            },
            Err(fault) => WsConnect::Retry(fault),
        }
    }

    fn on_connected(&mut self, ws: &mut PolledWs) -> Result<(), LinkFault> {
        if let Some(join) = &self.join {
            ws.send_or_queue(Message::text(join.clone()))
                .map_err(|e| fault_from_ws(&e))?;
        }
        let now = Instant::now();
        self.last_sent = now;
        self.last_heard = now;
        (self.emit)(BliveUpdate::Status(BliveStatus::Connected));
        Ok(())
    }

    fn poll_tick(&mut self, ws: &mut PolledWs) -> Result<WsStep, LinkFault> {
        if self.last_sent.elapsed() >= self.beat_every {
            ws.send_or_queue(self.beat.clone())
                .map_err(|e| fault_from_ws(&e))?;
            self.last_sent = Instant::now();
        }
        if self.last_heard.elapsed() >= self.silence {
            return Ok(WsStep::Disconnect(LinkFault::Silent));
        }
        Ok(WsStep::Continue)
    }

    fn poll_timeout(&self) -> Option<Duration> {
        let next_deadline = (self.last_sent + self.beat_every).min(self.last_heard + self.silence);
        Some(
            next_deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        )
    }

    fn on_message(&mut self, ws: &mut PolledWs, msg: Message) -> Result<Option<WsStep>, LinkFault> {
        let text = match msg {
            Message::Text(text) => text.as_str().to_owned(),
            // 彗星号 encrypts its messages.
            Message::Binary(frame) if matches!(self.feed, Feed::Comet(_)) => {
                match comet::decrypt(&frame) {
                    Some(text) => text,
                    None => return Ok(None),
                }
            }
            Message::Close(_) => return Ok(Some(WsStep::Disconnect(LinkFault::Closed))),
            _ => {
                self.last_heard = Instant::now();
                return Ok(None);
            }
        };
        self.last_heard = Instant::now();
        let incoming = match self.feed {
            Feed::Blivechat => protocol::parse(&text),
            Feed::Laplace => laplace::parse(&text),
            Feed::Comet(rooms) => comet::parse(&text, unix_millis(), rooms),
        };
        match incoming {
            // 彗星号's `pong` is the answer to ours.
            Some(Incoming::Heartbeat) if matches!(self.feed, Feed::Comet(_)) => {}
            Some(Incoming::Heartbeat) => {
                let answer = if self.feed == Feed::Laplace {
                    let ping: Value = serde_json::from_str(&text).unwrap_or_default();
                    Message::text(laplace::pong(&ping["timestamp"], unix_millis()))
                } else {
                    Message::text(HEARTBEAT_MESSAGE)
                };
                ws.send_or_queue(answer).map_err(|e| fault_from_ws(&e))?;
                self.last_sent = Instant::now();
            }
            Some(Incoming::Fatal { kind, message }) => {
                let code = match kind {
                    FatalKind::AuthCode => 1u64,
                    FatalKind::TooManyRetries => 2,
                    FatalKind::TooManyConnections => 3,
                    FatalKind::Other => 4,
                };
                if !self.stop.is_stopped() {
                    nanatype_diag::report!(
                        super::diag::LINK_FATAL,
                        feed = self.feed_code,
                        kind = code;
                        "{message}"
                    );
                }
                (self.emit)(BliveUpdate::Status(BliveStatus::Fatal(kind, message)));
                if kind == FatalKind::AuthCode {
                    // Wait for a new configuration.
                    return Ok(Some(WsStep::Stop));
                }
                self.suppress_disconnect_error = true;
                self.override_delay = Some(RETRY_AFTER_FATAL);
                return Ok(Some(WsStep::Disconnect(LinkFault::Closed)));
            }
            Some(Incoming::Event(event)) => (self.emit)(BliveUpdate::Chat(event)),
            Some(Incoming::Other) | None => {}
        }
        Ok(None)
    }

    fn on_disconnected(&mut self, fault: &LinkFault) {
        if std::mem::take(&mut self.suppress_disconnect_error) {
            return;
        }
        nanatype_diag::report!(super::diag::LINK_DROPPED, feed = self.feed_code; "{fault}");
        // A wrong token stays wrong; ask again now and then.
        if *fault == LinkFault::Unauthorized {
            self.override_delay = Some(RETRY_AFTER_FATAL);
        }
        (self.emit)(BliveUpdate::Status(BliveStatus::Error(fault.clone())));
    }

    fn override_retry_delay(&mut self) -> Option<Duration> {
        self.override_delay.take()
    }
}
