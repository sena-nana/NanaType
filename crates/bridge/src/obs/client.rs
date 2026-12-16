//! The connection thread: identify, follow the program scene, reconnect.

use std::collections::HashMap;
use std::net::TcpStream;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, unbounded};
use nanatype_model::LinkFault;
use nanatype_net::ws::{
    EpochWorker, MaybeTlsStream, Message, PolledWs, StopSignal, WebSocket, WsConnectOptions,
    WsPoller, WsWaker, fault_from_ws, maybe_tls_tcp, ws_connect_host, ws_idle,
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

struct Running {
    commands: Sender<Command>,
    waker: WsWaker,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.waker.wake();
    }
}

/// Owns the connection thread. Dropping it (or `set(None)`) stops the thread.
pub struct ObsHandle {
    worker: EpochWorker<ObsConfig, ObsEvent, Running>,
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
        self.worker.set(
            config,
            |epoch, update| ObsEvent { epoch, update },
            |emit| {
                emit(ObsUpdate::Scene(None));
                emit(ObsUpdate::Scenes(Vec::new()));
                emit(ObsUpdate::Status(ObsStatus::Off));
            },
            |cfg, stop, emit| {
                let (tx, rx) = unbounded();
                let poller = WsPoller::new().expect("create obs ws poller");
                let waker = poller.waker();
                thread::Builder::new()
                    .name("nanatype-obs".into())
                    .spawn(move || run(cfg, rx, stop, poller, emit))
                    .expect("spawn obs-websocket thread");
                Running {
                    commands: tx,
                    waker,
                }
            },
        );
    }

    /// Send `text` as a stream caption. Ignored while not connected; OBS
    /// itself drops it while it is not streaming.
    pub fn send_caption(&self, text: &str) {
        if let Some(r) = self.worker.state() {
            let _ = r.commands.send(Command::Caption(text.to_owned()));
            r.waker.wake();
        }
    }

    /// Give `source` in the program scene a bounding box of `size`. Ignored
    /// while not connected.
    pub fn set_bounds(&self, source: &str, size: [u32; 2]) {
        if let Some(r) = self.worker.state() {
            let _ = r.commands.send(Command::SetBounds {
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

fn run(
    config: ObsConfig,
    commands: Receiver<Command>,
    stop: Arc<StopSignal>,
    mut poller: WsPoller,
    emit: EmitFn,
) {
    loop {
        if stop.is_stopped() {
            return;
        }
        emit(ObsUpdate::Status(ObsStatus::Connecting));
        let ended = session(&config, &commands, &stop, &mut poller, &emit);
        emit(ObsUpdate::Scene(None));
        emit(ObsUpdate::Scenes(Vec::new()));
        match ended {
            Ended::Stopped => return,
            Ended::Fatal(status) => {
                let code = match status {
                    ObsStatus::NeedsPassword => 0u64,
                    ObsStatus::AuthFailed => 1,
                    _ => 2,
                };
                nanatype_diag::event!(super::diag::LINK_FATAL, kind = code);
                emit(ObsUpdate::Status(status));
                while commands.recv().is_ok() {}
                return;
            }
            Ended::Dropped(fault) => {
                nanatype_diag::report!(super::diag::LINK_DROPPED; "{fault}");
                emit(ObsUpdate::Status(ObsStatus::Error(fault)));
            }
        }
        // Commands sent while away mean nothing to the next connection.
        let until = Instant::now() + RETRY_AFTER;
        loop {
            match commands.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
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

struct Session<'a> {
    socket: PolledWs,
    emit: &'a EmitFn,
    next_id: u64,
    pending: HashMap<String, Pending>,
    scene: Option<ObsScene>,
    /// The program scene whose items were asked for last.
    wanted: Option<String>,
    /// A transform changed: report by the first deadline, the second capping
    /// a drag that never rests.
    report: Option<(Instant, Instant)>,
}

impl Session<'_> {
    fn send(&mut self, text: String) -> Result<(), LinkFault> {
        match self.socket.socket_mut().send(Message::text(text)) {
            Ok(()) => Ok(()),
            Err(e) if ws_idle(&e) => Ok(()),
            Err(e) => Err(fault_from_ws(&e)),
        }
    }

    fn request(&mut self, kind: &str, data: Value, what: Pending) -> Result<(), LinkFault> {
        self.next_id += 1;
        let id = self.next_id.to_string();
        self.pending.insert(id.clone(), what);
        self.send(protocol::request(kind, &id, data))
    }

    fn refresh(&mut self) -> Result<(), LinkFault> {
        self.scene_list()?;
        self.request("GetCurrentProgramScene", json!({}), Pending::Program)
    }

    fn scene_list(&mut self) -> Result<(), LinkFault> {
        self.request("GetSceneList", json!({}), Pending::SceneList)
    }

    fn items(&mut self, scene: String) -> Result<(), LinkFault> {
        self.wanted = Some(scene.clone());
        self.request(
            "GetSceneItemList",
            json!({ "sceneName": scene }),
            Pending::Items(scene),
        )
    }

    fn report_now(&mut self) {
        self.report = None;
        let scene = self.scene.clone().map(Arc::new);
        (self.emit)(ObsUpdate::Scene(scene));
    }

    fn program(&self) -> Option<&str> {
        self.scene.as_ref().map(|s| s.name.as_str())
    }

    fn command(&mut self, command: Command) -> Result<(), LinkFault> {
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
                self.send(protocol::set_bounds(&rid, &scene, id, size))
            }
            Command::Caption(text) => self.request(
                "SendStreamCaption",
                json!({ "captionText": text }),
                Pending::Caption,
            ),
        }
    }

    fn incoming(&mut self, message: Incoming) -> Result<(), LinkFault> {
        match message {
            Incoming::Response {
                id,
                ok,
                comment,
                data,
            } => match self.pending.remove(&id) {
                Some(Pending::Program) if ok => {
                    if let Some(name) = protocol::program_scene(&data) {
                        self.items(name)?;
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
                    self.report_now();
                }
                Some(Pending::SceneList) if ok => {
                    (self.emit)(ObsUpdate::Scenes(protocol::scene_names(&data)));
                }
                Some(Pending::Caption) => {}
                Some(_) if !ok => {
                    nanatype_diag::report!(super::diag::REQUEST_REFUSED; "{comment}");
                    (self.emit)(ObsUpdate::Refused(comment));
                }
                _ => {}
            },
            Incoming::Event { kind, data } => self.event(&kind, &data)?,
            _ => {}
        }
        Ok(())
    }

    fn event(&mut self, kind: &str, data: &Value) -> Result<(), LinkFault> {
        let in_program = data.get("sceneName").and_then(Value::as_str) == self.program();
        match kind {
            "CurrentProgramSceneChanged" => {
                if let Some(name) = protocol::program_scene(data) {
                    self.items(name)?;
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
                    self.items(name)?;
                }
            }
            "SceneNameChanged" | "InputNameChanged" | "SceneRemoved" => self.refresh()?,
            "SceneCreated" | "SceneListChanged" => self.scene_list()?,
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

fn session(
    config: &ObsConfig,
    commands: &Receiver<Command>,
    stop: &StopSignal,
    poller: &mut WsPoller,
    emit: &EmitFn,
) -> Ended {
    let opts = WsConnectOptions {
        handshake_timeout: Some(Duration::from_secs(2)),
        read_timeout: Some(HANDSHAKE_LIMIT),
        ..Default::default()
    };
    let mut socket = match ws_connect_host(&config.host, config.port, "", false, &opts) {
        Ok(socket) => socket,
        Err(e) => return Ended::Dropped(e),
    };
    let _socket_guard =
        stop.attach(maybe_tls_tcp(socket.get_ref()).and_then(|s| s.try_clone().ok()));
    if let Err(ended) = handshake(&mut socket, config, commands, stop) {
        let _ = socket.close(None);
        let _ = socket.flush();
        return ended;
    }
    let polled = match poller.attach(socket) {
        Ok(p) => p,
        Err(e) => return Ended::Dropped(LinkFault::from_io(&e)),
    };
    emit(ObsUpdate::Status(ObsStatus::Connected));
    let mut s = Session {
        socket: polled,
        emit,
        next_id: 0,
        pending: HashMap::new(),
        scene: None,
        wanted: None,
        report: None,
    };
    let result = (|| -> Result<Ended, LinkFault> {
        s.refresh()?;
        loop {
            loop {
                match commands.try_recv() {
                    Ok(command) => s.command(command)?,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(Ended::Stopped),
                }
            }
            if stop.is_stopped() {
                return Ok(Ended::Stopped);
            }
            let now = Instant::now();
            if let Some((at, _)) = s.report
                && now >= at
            {
                s.report_now();
            }
            if let Err(e) = s.socket.socket_mut().flush()
                && !ws_idle(&e)
            {
                return if stop.is_stopped() {
                    Ok(Ended::Stopped)
                } else {
                    Err(fault_from_ws(&e))
                };
            }
            loop {
                match s.socket.socket_mut().read() {
                    Ok(Message::Text(text)) => {
                        if let Some(message) = protocol::parse(text.as_str()) {
                            s.incoming(message)?;
                        }
                    }
                    Ok(Message::Close(_)) => {
                        return if stop.is_stopped() {
                            Ok(Ended::Stopped)
                        } else {
                            Err(LinkFault::Closed)
                        };
                    }
                    Ok(_) => {}
                    Err(e) if ws_idle(&e) => break,
                    Err(e) => {
                        return if stop.is_stopped() {
                            Ok(Ended::Stopped)
                        } else {
                            Err(fault_from_ws(&e))
                        };
                    }
                }
            }
            if stop.is_stopped() {
                return Ok(Ended::Stopped);
            }
            let now = Instant::now();
            let timeout = s.report.map(|(at, _)| {
                at.saturating_duration_since(now)
                    .max(Duration::from_millis(1))
            });
            poller
                .wait_socket(&s.socket, timeout)
                .map_err(|e| LinkFault::from_io(&e))?;
        }
    })();
    match result {
        Ok(ended) => {
            let _ = s.socket.socket_mut().close(None);
            let _ = s.socket.socket_mut().flush();
            ended
        }
        Err(fault) => Ended::Dropped(fault),
    }
}
