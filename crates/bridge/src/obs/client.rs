//! The connection thread: identify, follow the program scene, reconnect.

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, unbounded};
use nanatype_model::LinkFault;
use nanatype_net::ReconnectLoop;
use nanatype_net::ws::{
    EpochWorker, MaybeTlsStream, Message, PolledState, PolledWs, PolledWsHandler, PolledWsRunner,
    StopSignal, WebSocket, WsConnect, WsConnectOptions, WsPoller, WsStep, fault_from_ws,
    maybe_tls_tcp, ws_connect_host, ws_idle,
};
use serde_json::{Value, json};

use super::protocol::{self, Incoming, ObsItem};

const RETRY_AFTER: Duration = Duration::from_secs(3);
/// Hello and Identified come at once; anything slower is not obs-websocket.
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(5);
/// A drag sends a transform per frame: report once it rests this long…
const SETTLE: Duration = Duration::from_millis(300);
/// …or at least this often while it goes on.
const SETTLE_MAX: Duration = Duration::from_secs(1);

type ObsSocket = WebSocket<MaybeTlsStream<TcpStream>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObsConfig {
    pub host: String,
    pub port: u16,
    /// The obs-websocket server password, when it has one.
    pub password: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ObsStatus {
    #[default]
    Off,
    Connecting,
    Connected,
    /// The server wants a password and none is set. Not retried.
    NeedsPassword,
    /// The password was refused. Not retried.
    AuthFailed,
    /// The connection failed or dropped; it is retried.
    Error(LinkFault),
}

/// The program scene and what is placed in it (top level only).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObsScene {
    pub name: String,
    pub items: Vec<ObsItem>,
}

impl ObsScene {
    pub fn item(&self, source: &str) -> Option<&ObsItem> {
        self.items.iter().find(|i| i.source == source)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ObsUpdate {
    Status(ObsStatus),
    /// The program scene as it now stands; `None` while not connected.
    Scene(Option<Arc<ObsScene>>),
    /// Every scene's name, top first as OBS lists them; empty while not
    /// connected.
    Scenes(Vec<String>),
    /// OBS refused a request, in its own words.
    Refused(String),
}

/// An update stamped with the configuration it belongs to.
#[derive(Debug, Clone, PartialEq)]
pub struct ObsEvent {
    pub epoch: u64,
    pub update: ObsUpdate,
}

enum Command {
    SetBounds { source: String, size: [u32; 2] },
    Caption(String),
}

type EmitFn = Box<dyn Fn(ObsUpdate) + Send>;

/// Owns the connection thread. Dropping it (or `set(None)`) stops the thread.
pub struct ObsHandle {
    worker: EpochWorker<ObsConfig, ObsEvent, PolledState<Sender<Command>>>,
}

impl ObsHandle {
    pub fn new(deliver: impl Fn(ObsEvent) + Send + Sync + 'static) -> Self {
        Self {
            worker: EpochWorker::new(deliver),
        }
    }

    pub fn epoch(&self) -> u64 {
        self.worker.epoch()
    }

    /// Connect with `config`, reconnect after a change, or stop on `None`.
    pub fn set(&mut self, config: Option<ObsConfig>) {
        let stamp = |epoch, update| ObsEvent { epoch, update };
        let on_stop = |emit: &EmitFn| {
            emit(ObsUpdate::Scene(None));
            emit(ObsUpdate::Scenes(Vec::new()));
            emit(ObsUpdate::Status(ObsStatus::Off));
        };
        let Some(cfg) = config else {
            PolledWsRunner::stop_epoch(&mut self.worker, stamp, on_stop);
            return;
        };
        PolledWsRunner::spawn_epoch(
            &mut self.worker,
            Some(cfg),
            "nanatype-obs",
            ReconnectLoop::fixed(RETRY_AFTER),
            stamp,
            on_stop,
            |cfg, _stop, _waker, emit| {
                let (tx, rx) = unbounded();
                (
                    tx,
                    ObsHandler {
                        config: cfg,
                        commands: rx,
                        emit,
                        session: None,
                    },
                )
            },
        );
    }

    /// Send `text` as a stream caption. Ignored while not connected; OBS
    /// itself drops it while it is not streaming.
    pub fn send_caption(&self, text: &str) {
        if let Some(r) = self.worker.state() {
            let _ = r.state.send(Command::Caption(text.to_owned()));
            r.waker.wake();
        }
    }

    /// Give `source` in the program scene a bounding box of `size`. Ignored
    /// while not connected.
    pub fn set_bounds(&self, source: &str, size: [u32; 2]) {
        if let Some(r) = self.worker.state() {
            let _ = r.state.send(Command::SetBounds {
                source: source.to_owned(),
                size,
            });
            r.waker.wake();
        }
    }
}

enum Ended {
    Stopped,
    Dropped(LinkFault),
    /// Waits for a new configuration.
    Fatal(ObsStatus),
}

struct ObsHandler {
    config: ObsConfig,
    commands: Receiver<Command>,
    emit: EmitFn,
    session: Option<SessionState>,
}

impl PolledWsHandler for ObsHandler {
    fn wait_reconnect(&mut self, delay: Duration, stop: &StopSignal) -> bool {
        let until = Instant::now() + delay;
        loop {
            if stop.is_stopped() {
                return false;
            }
            match self
                .commands
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return !stop.is_stopped(),
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
    }

    fn connect(&mut self, poller: &mut WsPoller, stop: &StopSignal) -> WsConnect {
        (self.emit)(ObsUpdate::Status(ObsStatus::Connecting));
        let opts = WsConnectOptions {
            handshake_timeout: Some(Duration::from_secs(2)),
            read_timeout: Some(HANDSHAKE_LIMIT),
            ..Default::default()
        };
        let mut socket =
            match ws_connect_host(&self.config.host, self.config.port, "", false, &opts) {
                Ok(socket) => socket,
                Err(e) => return WsConnect::Retry(e),
            };
        let _socket_guard =
            stop.attach(maybe_tls_tcp(socket.get_ref()).and_then(|s| s.try_clone().ok()));
        if let Err(ended) = handshake(&mut socket, &self.config, &self.commands, stop) {
            let _ = socket.close(None);
            let _ = socket.flush();
            return match ended {
                Ended::Stopped => WsConnect::Stop,
                Ended::Dropped(fault) => WsConnect::Retry(fault),
                Ended::Fatal(status) => {
                    let code = match status {
                        ObsStatus::NeedsPassword => 0u64,
                        ObsStatus::AuthFailed => 1,
                        _ => 2,
                    };
                    nanatype_diag::event!(super::diag::LINK_FATAL, kind = code);
                    (self.emit)(ObsUpdate::Status(status));
                    while self.commands.recv().is_ok() {}
                    WsConnect::Stop
                }
            };
        }
        match poller.attach(socket) {
            Ok(p) => WsConnect::Connected(Box::new(p)),
            Err(e) => WsConnect::Retry(LinkFault::from_io(&e)),
        }
    }

    fn on_connected(&mut self, ws: &mut PolledWs) -> Result<(), LinkFault> {
        (self.emit)(ObsUpdate::Status(ObsStatus::Connected));
        let mut state = SessionState {
            next_id: 0,
            pending: HashMap::new(),
            scene: None,
            wanted: None,
            report: None,
        };
        state.refresh(ws)?;
        self.session = Some(state);
        Ok(())
    }

    fn poll_tick(&mut self, ws: &mut PolledWs) -> Result<WsStep, LinkFault> {
        let Some(state) = self.session.as_mut() else {
            return Ok(WsStep::Disconnect(LinkFault::Closed));
        };
        loop {
            match self.commands.try_recv() {
                Ok(command) => state.command(ws, command)?,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(WsStep::Stop),
            }
        }
        let now = Instant::now();
        if let Some((at, _)) = state.report
            && now >= at
        {
            state.report_now(&self.emit);
        }
        Ok(WsStep::Continue)
    }

    fn poll_timeout(&self) -> Option<Duration> {
        let now = Instant::now();
        self.session.as_ref().and_then(|state| {
            state.report.map(|(at, _)| {
                at.saturating_duration_since(now)
                    .max(Duration::from_millis(1))
            })
        })
    }

    fn on_message(&mut self, ws: &mut PolledWs, msg: Message) -> Result<Option<WsStep>, LinkFault> {
        let Some(state) = self.session.as_mut() else {
            return Ok(Some(WsStep::Disconnect(LinkFault::Closed)));
        };
        match msg {
            Message::Text(text) => {
                if let Some(message) = protocol::parse(text.as_str()) {
                    state.incoming(ws, &self.emit, message)?;
                }
                Ok(None)
            }
            Message::Close(_) => Ok(Some(WsStep::Disconnect(LinkFault::Closed))),
            _ => Ok(None),
        }
    }

    fn on_disconnected(&mut self, fault: &LinkFault) {
        self.session = None;
        (self.emit)(ObsUpdate::Scene(None));
        (self.emit)(ObsUpdate::Scenes(Vec::new()));
        nanatype_diag::report!(super::diag::LINK_DROPPED; "{fault}");
        (self.emit)(ObsUpdate::Status(ObsStatus::Error(fault.clone())));
    }
}

/// What a sent request was for.
enum Pending {
    Program,
    Items(String),
    SceneList,
    Bounds,
    /// A refusal is not news: OBS refuses captions while it isn't live.
    Caption,
}

struct SessionState {
    next_id: u64,
    pending: HashMap<String, Pending>,
    scene: Option<ObsScene>,
    /// The program scene whose items were asked for last.
    wanted: Option<String>,
    /// A transform changed: report by the first deadline, the second capping
    /// a drag that never rests.
    report: Option<(Instant, Instant)>,
}

impl SessionState {
    fn send(&mut self, ws: &mut PolledWs, text: String) -> Result<(), LinkFault> {
        ws.send_or_queue(Message::text(text))
            .map_err(|e| fault_from_ws(&e))
    }

    fn request(
        &mut self,
        ws: &mut PolledWs,
        kind: &str,
        data: Value,
        what: Pending,
    ) -> Result<(), LinkFault> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        self.pending.insert(id.clone(), what);
        self.send(ws, protocol::request(kind, &id, data))
    }

    fn refresh(&mut self, ws: &mut PolledWs) -> Result<(), LinkFault> {
        self.scene_list(ws)?;
        self.request(ws, "GetCurrentProgramScene", json!({}), Pending::Program)
    }

    fn scene_list(&mut self, ws: &mut PolledWs) -> Result<(), LinkFault> {
        self.request(ws, "GetSceneList", json!({}), Pending::SceneList)
    }

    fn items(&mut self, ws: &mut PolledWs, scene: String) -> Result<(), LinkFault> {
        self.wanted = Some(scene.clone());
        self.request(
            ws,
            "GetSceneItemList",
            json!({ "sceneName": scene }),
            Pending::Items(scene),
        )
    }

    fn report_now(&mut self, emit: &EmitFn) {
        self.report = None;
        let scene = self.scene.clone().map(Arc::new);
        emit(ObsUpdate::Scene(scene));
    }

    fn program(&self) -> Option<&str> {
        self.scene.as_ref().map(|s| s.name.as_str())
    }

    fn command(&mut self, ws: &mut PolledWs, command: Command) -> Result<(), LinkFault> {
        match command {
            Command::SetBounds { source, size } => {
                let Some((scene, id)) = self
                    .scene
                    .as_ref()
                    .and_then(|s| Some((s.name.clone(), s.item(&source)?.id)))
                else {
                    return Ok(());
                };
                self.next_id += 1;
                let rid = self.next_id.to_string();
                self.pending.insert(rid.clone(), Pending::Bounds);
                self.send(ws, protocol::set_bounds(&rid, &scene, id, size))
            }
            Command::Caption(text) => self.request(
                ws,
                "SendStreamCaption",
                json!({ "captionText": text }),
                Pending::Caption,
            ),
        }
    }

    fn incoming(
        &mut self,
        ws: &mut PolledWs,
        emit: &EmitFn,
        message: Incoming,
    ) -> Result<(), LinkFault> {
        match message {
            Incoming::Response {
                id,
                ok,
                comment,
                data,
            } => match self.pending.remove(&id) {
                Some(Pending::Program) if ok => {
                    if let Some(name) = protocol::program_scene(&data) {
                        self.items(ws, name)?;
                    }
                }
                Some(Pending::Items(scene)) if ok => {
                    // The program scene may have changed again since.
                    if self.wanted.as_deref() != Some(scene.as_str()) {
                        return Ok(());
                    }
                    self.scene = Some(ObsScene {
                        name: scene,
                        items: protocol::scene_items(&data),
                    });
                    self.report_now(emit);
                }
                Some(Pending::SceneList) if ok => {
                    emit(ObsUpdate::Scenes(protocol::scene_names(&data)));
                }
                Some(Pending::Caption) => {}
                Some(_) if !ok => {
                    nanatype_diag::report!(super::diag::REQUEST_REFUSED; "{comment}");
                    emit(ObsUpdate::Refused(comment));
                }
                _ => {}
            },
            Incoming::Event { kind, data } => self.event(ws, &kind, &data)?,
            _ => {}
        }
        Ok(())
    }

    fn event(&mut self, ws: &mut PolledWs, kind: &str, data: &Value) -> Result<(), LinkFault> {
        let in_program = data.get("sceneName").and_then(Value::as_str) == self.program();
        match kind {
            "CurrentProgramSceneChanged" => {
                if let Some(name) = protocol::program_scene(data) {
                    self.items(ws, name)?;
                }
            }
            "SceneItemTransformChanged" if in_program => {
                let id = data.get("sceneItemId").and_then(Value::as_i64);
                let transform = data.get("sceneItemTransform").map(protocol::transform);
                if let (Some(id), Some(transform), Some(scene)) = (id, transform, &mut self.scene)
                    && let Some(item) = scene.items.iter_mut().find(|i| i.id == id)
                    && item.transform != transform
                {
                    item.transform = transform;
                    let now = Instant::now();
                    let cap = self.report.map_or(now + SETTLE_MAX, |(_, cap)| cap);
                    self.report = Some(((now + SETTLE).min(cap), cap));
                }
            }
            "SceneItemCreated" | "SceneItemRemoved" | "SceneItemListReindexed" if in_program => {
                if let Some(name) = self.program().map(str::to_owned) {
                    self.items(ws, name)?;
                }
            }
            "SceneNameChanged" | "InputNameChanged" | "SceneRemoved" => self.refresh(ws)?,
            "SceneCreated" | "SceneListChanged" => self.scene_list(ws)?,
            _ => {}
        }
        Ok(())
    }
}

/// Read until Hello and Identified; a close in between is a refusal.
fn handshake(
    socket: &mut ObsSocket,
    config: &ObsConfig,
    commands: &Receiver<Command>,
    stop: &StopSignal,
) -> Result<(), Ended> {
    let until = Instant::now() + HANDSHAKE_LIMIT;
    let mut identified = false;
    while !identified {
        if stop.is_stopped() || commands_closed(commands) {
            return Err(Ended::Stopped);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Ended::Dropped(LinkFault::TimedOut));
        }
        if let Some(tcp) = maybe_tls_tcp(socket.get_ref()) {
            let _ = tcp.set_read_timeout(Some(left));
        }
        match socket.read() {
            Ok(Message::Text(text)) => match protocol::parse(text.as_str()) {
                Some(Incoming::Hello(hello)) => {
                    let identify = protocol::identify(&hello, config.password.as_deref())
                        .map_err(|_| Ended::Fatal(ObsStatus::NeedsPassword))?;
                    socket
                        .send(Message::text(identify))
                        .map_err(|e| Ended::Dropped(fault_from_ws(&e)))?;
                }
                Some(Incoming::Identified) => identified = true,
                _ => {}
            },
            Ok(Message::Close(frame)) => {
                if stop.is_stopped() {
                    return Err(Ended::Stopped);
                }
                let code = frame.map(|f| u16::from(f.code));
                return Err(if code == Some(protocol::CLOSE_AUTH_FAILED) {
                    Ended::Fatal(ObsStatus::AuthFailed)
                } else {
                    Ended::Dropped(LinkFault::Closed)
                });
            }
            Ok(_) => {}
            Err(e) if ws_idle(&e) => {}
            Err(e) => {
                return Err(if stop.is_stopped() {
                    Ended::Stopped
                } else {
                    Ended::Dropped(fault_from_ws(&e))
                });
            }
        }
    }
    Ok(())
}

/// The handle is gone (or replaced). Commands that came in are dropped.
fn commands_closed(commands: &Receiver<Command>) -> bool {
    loop {
        match commands.try_recv() {
            Ok(_) => {}
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => return true,
        }
    }
}
