//! Localhost WebSocket broadcast. Every event goes to every client as JSON:
//! `{"type":"expression","name":"smile","intensity":null}`.

use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use nanatype_model::LinkFault;
use nanatype_net::ws::{Message, WebSocket, tungstenite, ws_idle};
use polling::{Event, Events, Poller};
use tungstenite::HandshakeError;
use tungstenite::handshake::MidHandshake;
use tungstenite::handshake::server::{NoCallback, ServerHandshake};

use crate::{BridgeEvent, BridgeStatus, Sink, StatusFn};

const LISTENER_KEY: usize = 0;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WsConfig {
    pub port: u16,
}

pub(crate) struct WsServer {
    config: WsConfig,
    tx: Sender<String>,
    stopped: Arc<AtomicBool>,
    poller: Arc<Poller>,
}

impl Drop for WsServer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.poller.notify();
    }
}

impl WsServer {
    pub fn start(config: WsConfig, status: StatusFn) -> Self {
        let (tx, rx) = unbounded::<String>();
        let stopped = Arc::new(AtomicBool::new(false));
        let poller = Arc::new(Poller::new().expect("create ws poller"));
        let worker_stopped = Arc::clone(&stopped);
        let worker_poller = Arc::clone(&poller);
        let port = config.port;
        thread::Builder::new()
            .name("nanatype-ws".into())
            .spawn(move || run(port, rx, worker_stopped, worker_poller, status))
            .expect("spawn ws thread");
        Self {
            config,
            tx,
            stopped,
            poller,
        }
    }

    pub fn config(&self) -> &WsConfig {
        &self.config
    }

    pub fn emit(&self, event: &BridgeEvent) {
        if let Ok(json) = serde_json::to_string(event) {
            let _ = self.tx.send(json);
            let _ = self.poller.notify();
        }
    }
}

enum ClientStage {
    Handshake {
        mid: Option<MidHandshake<ServerHandshake<TcpStream, NoCallback>>>,
        deadline: Instant,
    },
    Ready {
        ws: WebSocket<TcpStream>,
        write_pending: bool,
    },
}

struct ClientSlot {
    key: usize,
    stage: ClientStage,
    poller: Arc<Poller>,
}

impl ClientSlot {
    fn stream_ref(&self) -> &TcpStream {
        match &self.stage {
            ClientStage::Handshake { mid, .. } => {
                mid.as_ref().expect("mid handshake").get_ref().get_ref()
            }
            ClientStage::Ready { ws, .. } => ws.get_ref(),
        }
    }

    fn is_ready(&self) -> bool {
        matches!(self.stage, ClientStage::Ready { .. })
    }

    fn wants_all(&self) -> bool {
        matches!(
            self.stage,
            ClientStage::Handshake { .. }
                | ClientStage::Ready {
                    write_pending: true,
                    ..
                }
        )
    }

    fn rearm(&self) -> io::Result<()> {
        let event = if self.wants_all() {
            Event::all(self.key)
        } else {
            Event::readable(self.key)
        };
        self.poller.modify(self.stream_ref(), event)
    }
}

impl Drop for ClientSlot {
    fn drop(&mut self) {
        if let ClientStage::Ready { ws, .. } = &mut self.stage {
            let _ = ws.close(None);
        }
        if !matches!(self.stage, ClientStage::Handshake { mid: None, .. }) {
            let _ = self.poller.delete(self.stream_ref());
        }
    }
}

struct ListenerGuard {
    listener: TcpListener,
    poller: Arc<Poller>,
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        let _ = self.poller.delete(&self.listener);
    }
}

fn accept_pending(
    listener: &TcpListener,
    poller: &Arc<Poller>,
    next_key: &mut usize,
    clients: &mut Vec<ClientSlot>,
) {
    loop {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(_) => break,
        };
        if stream.set_nonblocking(true).is_err() {
            continue;
        }
        let key = *next_key;
        *next_key = (*next_key).wrapping_add(1).max(1);
        match tungstenite::accept(stream) {
            Ok(ws) => {
                // SAFETY: `ClientSlot` owns `ws` and deletes its `TcpStream` from `poller` in `Drop`.
                if unsafe { poller.add(ws.get_ref(), Event::readable(key)) }.is_ok() {
                    clients.push(ClientSlot {
                        key,
                        stage: ClientStage::Ready {
                            ws,
                            write_pending: false,
                        },
                        poller: Arc::clone(poller),
                    });
                }
            }
            Err(HandshakeError::Interrupted(mid)) => {
                // SAFETY: `ClientSlot` owns `mid` and deletes its `TcpStream` from `poller` in `Drop`.
                if unsafe { poller.add(mid.get_ref().get_ref(), Event::all(key)) }.is_ok() {
                    clients.push(ClientSlot {
                        key,
                        stage: ClientStage::Handshake {
                            mid: Some(mid),
                            deadline: Instant::now() + HANDSHAKE_TIMEOUT,
                        },
                        poller: Arc::clone(poller),
                    });
                }
            }
            Err(HandshakeError::Failure(_)) => {}
        }
    }
}

fn run(
    port: u16,
    rx: Receiver<String>,
    stopped: Arc<AtomicBool>,
    poller: Arc<Poller>,
    status: StatusFn,
) {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            let fault = if e.kind() == io::ErrorKind::AddrInUse {
                LinkFault::PortInUse(port)
            } else {
                LinkFault::from_io(&e)
            };
            status(BridgeStatus::Error(Sink::WebSocket, fault));
            return;
        }
    };
    if let Err(e) = listener.set_nonblocking(true) {
        status(BridgeStatus::Error(Sink::WebSocket, LinkFault::from_io(&e)));
        return;
    }
    // SAFETY: `listener_guard` deletes `listener` from `poller` before it drops.
    if let Err(e) = unsafe { poller.add(&listener, Event::readable(LISTENER_KEY)) } {
        status(BridgeStatus::Error(Sink::WebSocket, LinkFault::from_io(&e)));
        return;
    }
    let listener_guard = ListenerGuard {
        listener,
        poller: Arc::clone(&poller),
    };

    status(BridgeStatus::Connected(Sink::WebSocket));
    let mut clients: Vec<ClientSlot> = Vec::new();
    let mut next_key: usize = 1;
    let mut reported = usize::MAX;
    let mut events = Events::new();

    loop {
        if stopped.load(Ordering::Acquire) {
            return;
        }

        // Advance handshakes and drain/flush active clients.
        let now = Instant::now();
        clients.retain_mut(|slot| match &mut slot.stage {
            ClientStage::Handshake { mid, deadline } => {
                if now >= *deadline {
                    return false;
                }
                let Some(pending) = mid.take() else {
                    return false;
                };
                match pending.handshake() {
                    Ok(ws) => {
                        slot.stage = ClientStage::Ready {
                            ws,
                            write_pending: false,
                        };
                        true
                    }
                    Err(HandshakeError::Interrupted(next)) => {
                        *mid = Some(next);
                        true
                    }
                    Err(HandshakeError::Failure(_)) => false,
                }
            }
            ClientStage::Ready { ws, write_pending } => {
                match ws.flush() {
                    Ok(()) => *write_pending = false,
                    Err(e) if ws_idle(&e) => *write_pending = true,
                    Err(_) => return false,
                }
                loop {
                    match ws.read() {
                        Ok(Message::Close(_)) => return false,
                        Ok(_) => {}
                        Err(e) if ws_idle(&e) => break,
                        Err(_) => return false,
                    }
                }
                match ws.flush() {
                    Ok(()) => *write_pending = false,
                    Err(e) if ws_idle(&e) => *write_pending = true,
                    Err(_) => return false,
                }
                true
            }
        });

        let batch: Vec<String> = rx.try_iter().collect();
        if !batch.is_empty() {
            clients.retain_mut(|slot| {
                let ClientStage::Ready { ws, write_pending } = &mut slot.stage else {
                    return true;
                };
                for m in &batch {
                    match ws.write(Message::text(m.clone())) {
                        Ok(()) => {}
                        Err(e) if ws_idle(&e) => *write_pending = true,
                        Err(_) => return false,
                    }
                }
                match ws.flush() {
                    Ok(()) => {
                        *write_pending = false;
                        true
                    }
                    Err(e) if ws_idle(&e) => {
                        *write_pending = true;
                        true
                    }
                    Err(_) => false,
                }
            });
        }

        let ready_count = clients.iter().filter(|c| c.is_ready()).count();
        if ready_count != reported {
            reported = ready_count;
            status(BridgeStatus::Clients(reported));
        }

        if stopped.load(Ordering::Acquire) {
            return;
        }

        let _ = poller.modify(&listener_guard.listener, Event::readable(LISTENER_KEY));
        let mut timeout = None;
        let now = Instant::now();
        clients.retain(|slot| {
            if let ClientStage::Handshake { deadline, .. } = slot.stage {
                let left = deadline
                    .saturating_duration_since(now)
                    .max(Duration::from_millis(1));
                timeout = Some(timeout.map_or(left, |cur: Duration| cur.min(left)));
            }
            slot.rearm().is_ok()
        });

        events.clear();
        if poller.wait(&mut events, timeout).is_err() {
            return;
        }
        if stopped.load(Ordering::Acquire) {
            return;
        }
        if events.iter().any(|ev| ev.key == LISTENER_KEY) {
            accept_pending(
                &listener_guard.listener,
                &poller,
                &mut next_key,
                &mut clients,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_receive_broadcast_json() {
        let probe = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        let server = WsServer::start(WsConfig { port }, Arc::new(|_| {}));
        let mut client = None;
        for _ in 0..50 {
            if let Ok(stream) = TcpStream::connect(("127.0.0.1", port))
                && let Ok((ws, _)) = tungstenite::client(format!("ws://127.0.0.1:{port}"), stream)
            {
                client = Some(ws);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let mut client = client.expect("server accepts");
        client
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        // The server may not have registered the client yet; send until it arrives.
        let mut got = None;
        for _ in 0..30 {
            server.emit(&BridgeEvent::Speaking { speaking: true });
            match client.read() {
                Ok(Message::Text(t)) => {
                    got = Some(t.to_string());
                    break;
                }
                _ => thread::sleep(Duration::from_millis(20)),
            }
        }
        let text = got.expect("event delivered");
        assert_eq!(text, r#"{"type":"speaking","speaking":true}"#);
        drop(server);
    }
}
