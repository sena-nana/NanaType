//! One anonymous IRC connection to one channel, driven by [`PolledWsRunner`].
use super::{
    ConnectionState, Event, Room,
    irc::{self, Incoming},
};
use nanatype_model::LinkFault;
use nanatype_net::ReconnectLoop;
use nanatype_net::ws::{
    Message, PolledWs, PolledWsHandler, StopSignal, WebSocketConfig, WsConnect, WsConnectOptions,
    WsPoller, WsStep, fault_from_ws, ws_connect,
};
use std::time::{Duration, Instant};

const PING_EVERY: Duration = Duration::from_secs(60);
const SILENCE: Duration = Duration::from_secs(90);
const JOIN_DEADLINE: Duration = Duration::from_secs(15);

pub(crate) struct TwitchIrcHandler {
    endpoint: String,
    channel: String,
    on_room: Box<dyn Fn(Room) + Send>,
    emit: Box<dyn Fn(Event) + Send>,
    backoff: ReconnectLoop,
    started: Instant,
    heard: Instant,
    pinged: Instant,
    room: bool,
    pending_error: Option<String>,
    reconnect_requested: bool,
}

impl TwitchIrcHandler {
    pub fn new(
        endpoint: String,
        channel: String,
        on_room: Box<dyn Fn(Room) + Send>,
        emit: Box<dyn Fn(Event) + Send>,
    ) -> Self {
        let now = Instant::now();
        Self {
            endpoint,
            channel,
            on_room,
            emit,
            backoff: ReconnectLoop::new(Duration::from_secs(1), Duration::from_secs(30)),
            started: now,
            heard: now,
            pinged: now,
            room: false,
            pending_error: None,
            reconnect_requested: false,
        }
    }

    fn say(&mut self, ws: &mut PolledWs, line: &str) -> Result<(), LinkFault> {
        ws.send_or_queue(Message::text(line.to_owned()))
            .map_err(|e| {
                self.pending_error = Some("disconnected".into());
                fault_from_ws(&e)
            })
    }
}

impl PolledWsHandler for TwitchIrcHandler {
    fn connect(&mut self, poller: &mut WsPoller, stop: &StopSignal) -> WsConnect {
        if stop.is_stopped() {
            return WsConnect::Stop;
        }
        (self.emit)(Event::Connection(ConnectionState::Connecting));
        self.room = false;
        self.pending_error = None;
        self.reconnect_requested = false;

        let config = WebSocketConfig::default()
            .max_message_size(Some(1 << 20))
            .max_frame_size(Some(1 << 20));
        let opts = WsConnectOptions {
            connect_timeout: Duration::from_secs(3),
            handshake_timeout: Some(Duration::from_secs(5)),
            write_timeout: Some(Duration::from_secs(2)),
            config: Some(config),
            ..Default::default()
        };
        match ws_connect(&self.endpoint, &opts) {
            Ok(socket) => match poller.attach(socket) {
                Ok(polled) => WsConnect::Connected(Box::new(polled)),
                Err(e) => {
                    self.pending_error = Some("transport-connect-failed".into());
                    WsConnect::Retry(LinkFault::from_io(&e))
                }
            },
            Err(fault) => {
                self.pending_error = Some("transport-connect-failed".into());
                WsConnect::Retry(fault)
            }
        }
    }

    fn on_connected(&mut self, ws: &mut PolledWs) -> Result<(), LinkFault> {
        let now = Instant::now();
        self.started = now;
        self.heard = now;
        self.pinged = now;
        self.say(ws, "CAP REQ :twitch.tv/tags twitch.tv/commands")?;
        let nick = format!("NICK {}", irc::anonymous_nick());
        self.say(ws, &nick)?;
        let join = format!("JOIN #{}", self.channel);
        self.say(ws, &join)?;
        Ok(())
    }

    fn poll_tick(&mut self, ws: &mut PolledWs) -> Result<WsStep, LinkFault> {
        if self.pinged.elapsed() >= PING_EVERY {
            self.say(ws, "PING :nanatype")?;
            self.pinged = Instant::now();
        }
        if self.heard.elapsed() >= SILENCE {
            self.pending_error = Some("heartbeat-timeout".into());
            return Ok(WsStep::Disconnect(LinkFault::Silent));
        }
        if !self.room && self.started.elapsed() >= JOIN_DEADLINE {
            self.pending_error = Some("channel-unavailable".into());
            return Ok(WsStep::Disconnect(LinkFault::Silent));
        }
        Ok(WsStep::Continue)
    }

    fn poll_timeout(&self) -> Option<Duration> {
        let next_deadline = (self.pinged + PING_EVERY).min(self.heard + SILENCE);
        let next_deadline = if self.room {
            next_deadline
        } else {
            next_deadline.min(self.started + JOIN_DEADLINE)
        };
        Some(
            next_deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1)),
        )
    }

    fn on_message(&mut self, ws: &mut PolledWs, msg: Message) -> Result<Option<WsStep>, LinkFault> {
        match msg {
            Message::Text(text) => {
                self.heard = Instant::now();
                for raw in text.as_str().split("\r\n").filter(|l| !l.is_empty()) {
                    let Some(line) = irc::parse(raw) else {
                        continue;
                    };
                    match irc::interpret(&line, &self.channel) {
                        Incoming::Ping(token) => {
                            let pong = format!("PONG :{token}");
                            self.say(ws, &pong)?;
                        }
                        Incoming::Reconnect => {
                            self.reconnect_requested = true;
                            return Ok(Some(WsStep::Disconnect(LinkFault::Closed)));
                        }
                        Incoming::Joined(r) => {
                            // ROOMSTATE repeats whenever a chat mode changes.
                            if !self.room {
                                self.room = true;
                                self.backoff.reset();
                                (self.on_room)(r.clone());
                                (self.emit)(Event::Connection(ConnectionState::Connected(r)));
                            }
                        }
                        Incoming::Event(event) if self.room => (self.emit)(event),
                        Incoming::Refused(code) => {
                            self.pending_error = Some(code);
                            return Ok(Some(WsStep::Disconnect(LinkFault::Refused)));
                        }
                        _ => {}
                    }
                }
                Ok(None)
            }
            Message::Close(_) => {
                self.pending_error = Some("disconnected".into());
                Ok(Some(WsStep::Disconnect(LinkFault::Closed)))
            }
            _ => Ok(None),
        }
    }

    fn on_disconnected(&mut self, _fault: &LinkFault) {
        if self.reconnect_requested {
            return;
        }
        let code = self
            .pending_error
            .take()
            .unwrap_or_else(|| "disconnected".into());
        (self.emit)(Event::Connection(ConnectionState::Error(code)));
    }

    fn override_retry_delay(&mut self) -> Option<Duration> {
        if std::mem::take(&mut self.reconnect_requested) {
            Some(Duration::from_secs(1))
        } else {
            Some(self.backoff.next_delay())
        }
    }
}
