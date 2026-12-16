//! WebSocket connections (plain and TLS), IPv6 formatting, fault mapping,
//! and cancellation-aware socket guards.

use std::io;
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use nanatype_model::LinkFault;
pub use tungstenite;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::HandshakeRole;
use tungstenite::http::HeaderValue;
pub use tungstenite::protocol::WebSocketConfig;
pub use tungstenite::stream::MaybeTlsStream;
pub use tungstenite::{Message, WebSocket};

/// Map a `tungstenite::Error` to [`LinkFault`].
pub fn fault_from_ws(e: &tungstenite::Error) -> LinkFault {
    match e {
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            LinkFault::Closed
        }
        tungstenite::Error::Io(io) => LinkFault::from_io(io),
        tungstenite::Error::Http(response) if response.status().as_u16() == 401 => {
            LinkFault::Unauthorized
        }
        other => LinkFault::Other(other.to_string()),
    }
}

/// Map a failed WebSocket handshake on a blocking stream to [`LinkFault`],
/// where an interrupted handshake means its read timed out.
pub fn fault_from_handshake<R: HandshakeRole>(e: tungstenite::HandshakeError<R>) -> LinkFault {
    match e {
        tungstenite::HandshakeError::Failure(e) => fault_from_ws(&e),
        tungstenite::HandshakeError::Interrupted(_) => LinkFault::TimedOut,
    }
}

/// A WebSocket read that timed out: nothing arrived yet.
pub fn ws_idle(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(
        io.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ))
}

/// Underlying `TcpStream` of a plain or rustls WebSocket stream.
pub fn maybe_tls_tcp(stream: &MaybeTlsStream<TcpStream>) -> Option<&TcpStream> {
    match stream {
        MaybeTlsStream::Plain(s) => Some(s),
        MaybeTlsStream::Rustls(s) => Some(&s.sock),
        _ => None,
    }
}

/// Returns `true` when a TLS WebSocket stream already has decrypted plaintext
/// buffered in memory (or a pending TLS close/state) that must be read before
/// blocking in the socket poller.
pub fn tls_has_buffered_read(stream: &MaybeTlsStream<TcpStream>) -> bool {
    match stream {
        MaybeTlsStream::Rustls(tls) => !tls.conn.wants_read(),
        _ => false,
    }
}

const SOCKET_KEY: usize = 1;

/// Thread-safe handle for waking a [`WsPoller`] out of [`WsPoller::wait_socket`].
#[derive(Clone)]
pub struct WsWaker {
    poller: Arc<polling::Poller>,
}

impl WsWaker {
    /// Wake the associated poller immediately.
    pub fn wake(&self) {
        let _ = self.poller.notify();
    }
}

/// Non-blocking WebSocket event poller backed by OS readiness (`polling`).
pub struct WsPoller {
    poller: Arc<polling::Poller>,
    events: polling::Events,
}

impl WsPoller {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            poller: Arc::new(polling::Poller::new()?),
            events: polling::Events::new(),
        })
    }

    pub fn waker(&self) -> WsWaker {
        WsWaker {
            poller: Arc::clone(&self.poller),
        }
    }

    /// Switch `socket`'s TCP stream to non-blocking mode and register it with
    /// this poller under an RAII guard that deletes it before dropping.
    pub fn attach(&self, socket: WebSocket<MaybeTlsStream<TcpStream>>) -> io::Result<PolledWs> {
        let mut registered = false;
        if let Some(tcp) = maybe_tls_tcp(socket.get_ref()) {
            tcp.set_nonblocking(true)?;
            // SAFETY: `PolledWs` owns `socket` and calls `poller.delete(tcp)` in
            // `Drop::drop` before `socket` (and its underlying `TcpStream`) is dropped.
            unsafe {
                self.poller.add(tcp, polling::Event::readable(SOCKET_KEY))?;
            }
            registered = true;
        }
        Ok(PolledWs {
            socket,
            poller: Arc::clone(&self.poller),
            registered,
        })
    }

    /// Wait until `conn` has readable I/O, buffered TLS plaintext, a waker
    /// notification, or `timeout` elapses.
    pub fn wait_socket(&mut self, conn: &PolledWs, timeout: Option<Duration>) -> io::Result<()> {
        if conn.has_buffered_read() {
            return Ok(());
        }
        if conn.registered
            && let Some(tcp) = maybe_tls_tcp(conn.socket.get_ref())
        {
            self.poller
                .modify(tcp, polling::Event::readable(SOCKET_KEY))?;
        }
        self.events.clear();
        self.poller.wait(&mut self.events, timeout)?;
        Ok(())
    }
}

/// RAII wrapper keeping a non-blocking WebSocket registered with [`WsPoller`]
/// and automatically deleting it on drop/close.
pub struct PolledWs {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    poller: Arc<polling::Poller>,
    registered: bool,
}

impl PolledWs {
    pub fn socket(&self) -> &WebSocket<MaybeTlsStream<TcpStream>> {
        &self.socket
    }

    pub fn socket_mut(&mut self) -> &mut WebSocket<MaybeTlsStream<TcpStream>> {
        &mut self.socket
    }

    pub fn has_buffered_read(&self) -> bool {
        tls_has_buffered_read(self.socket.get_ref())
    }
}

impl Drop for PolledWs {
    fn drop(&mut self) {
        if self.registered
            && let Some(tcp) = maybe_tls_tcp(self.socket.get_ref())
        {
            let _ = self.poller.delete(tcp);
        }
        self.registered = false;
    }
}

struct RunningWorker<C, S> {
    config: C,
    state: S,
    stop: Arc<StopSignal>,
}

impl<C, S> Drop for RunningWorker<C, S> {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Shared epoch-guarded worker handle for single-connection background clients
/// (`BliveHandle`, `ObsHandle`).
pub struct EpochWorker<C, E, S = ()> {
    deliver: Arc<dyn Fn(E) + Send + Sync>,
    epoch: u64,
    running: Option<RunningWorker<C, S>>,
}

impl<C: Clone + PartialEq, E, S> EpochWorker<C, E, S> {
    pub fn new(deliver: impl Fn(E) + Send + Sync + 'static) -> Self {
        Self {
            deliver: Arc::new(deliver),
            epoch: 0,
            running: None,
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn state(&self) -> Option<&S> {
        self.running.as_ref().map(|r| &r.state)
    }

    pub fn config(&self) -> Option<&C> {
        self.running.as_ref().map(|r| &r.config)
    }

    pub fn take_config(&mut self) -> Option<C> {
        self.running.take().map(|r| r.config.clone())
    }

    /// Replace the running worker when `config` differs from the active one.
    /// Drops the previous worker (cancelling its `StopSignal`) before advancing
    /// `epoch` and invoking `on_stop` or `spawn`.
    pub fn set<U: 'static>(
        &mut self,
        config: Option<C>,
        stamp: fn(u64, U) -> E,
        on_stop: impl FnOnce(&Box<dyn Fn(U) + Send>),
        spawn: impl FnOnce(C, Arc<StopSignal>, Box<dyn Fn(U) + Send>) -> S,
    ) where
        E: 'static,
    {
        if self.running.as_ref().map(|r| &r.config) == config.as_ref() {
            return;
        }
        self.running = None;
        self.epoch += 1;
        let deliver = Arc::clone(&self.deliver);
        let epoch = self.epoch;
        let emit: Box<dyn Fn(U) + Send> = Box::new(move |update| deliver(stamp(epoch, update)));
        let Some(config) = config else {
            on_stop(&emit);
            return;
        };
        let stop = StopSignal::new();
        let state = spawn(config.clone(), Arc::clone(&stop), emit);
        self.running = Some(RunningWorker {
            config,
            state,
            stop,
        });
    }
}

/// Cancellation signal shared between a handle thread and a blocking socket worker.
pub struct StopSignal {
    stopped: AtomicBool,
    wake: Condvar,
    socket: Mutex<Option<TcpStream>>,
}

/// Clears the active socket slot when dropped so a stopped handle does not hold a closed socket.
pub struct SocketGuard<'a>(&'a StopSignal);

impl Drop for SocketGuard<'_> {
    fn drop(&mut self) {
        *self.0.socket.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Owned [`SocketGuard`] variant for workers holding `&Arc<StopSignal>` across `&mut self` calls.
pub struct OwnedSocketGuard(Arc<StopSignal>);

impl Drop for OwnedSocketGuard {
    fn drop(&mut self) {
        *self.0.socket.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl StopSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            stopped: AtomicBool::new(false),
            wake: Condvar::new(),
            socket: Mutex::new(None),
        })
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        let stream = self
            .socket
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|s| s.try_clone().ok());
        if let Some(stream) = stream {
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.wake.notify_all();
    }

    pub fn attach(&self, stream: Option<TcpStream>) -> SocketGuard<'_> {
        self.attach_slot(stream);
        SocketGuard(self)
    }

    pub fn attach_owned(self: &Arc<Self>, stream: Option<TcpStream>) -> OwnedSocketGuard {
        self.attach_slot(stream);
        OwnedSocketGuard(Arc::clone(self))
    }

    fn attach_slot(&self, stream: Option<TcpStream>) {
        let mut slot = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_stopped() {
            if let Some(stream) = stream {
                let _ = stream.shutdown(Shutdown::Both);
            }
        } else {
            *slot = stream;
        }
    }

    /// Sleep for `duration`, waking early if cancelled. Returns `true` if stopped.
    pub fn wait(&self, duration: Duration) -> bool {
        let deadline = Instant::now() + duration;
        let mut guard = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        while !self.is_stopped() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let (next, _) = self
                .wake
                .wait_timeout(guard, left)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
        true
    }

    /// Block until [`Self::cancel`] is called.
    pub fn wait_forever(&self) {
        let mut guard = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        while !self.is_stopped() {
            guard = self.wake.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
}

/// Resolve `(host, port)` socket addresses sorted with IPv4 addresses first.
///
/// Windows resolves `localhost` to `[::1]` ahead of `127.0.0.1` and stalls
/// ~2s before refusing an IPv4-only server.
pub fn resolve_addrs_ipv4_first(host: &str, port: u16) -> Result<Vec<SocketAddr>, LinkFault> {
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    let unresolved = || LinkFault::Unresolved(host.to_owned());
    let mut addrs: Vec<_> = (bare_host, port)
        .to_socket_addrs()
        .map_err(|_| unresolved())?
        .collect();
    if addrs.is_empty() {
        return Err(unresolved());
    }
    addrs.sort_by_key(|a| a.is_ipv6());
    Ok(addrs)
}

/// Connect to the first reachable address resolved from `(host, port)`,
/// trying IPv4 addresses before IPv6 and waiting up to `timeout` per address.
pub fn tcp_connect_timeout(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<TcpStream, LinkFault> {
    let addrs = resolve_addrs_ipv4_first(host, port)?;
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(e) => last_err = Some(e),
        }
    }
    Err(LinkFault::from_io(
        last_err.as_ref().expect("addrs is non-empty"),
    ))
}

/// Format a `ws://` or `wss://` URL, bracketing IPv6 literals and omitting the
/// default port (`80` for `ws`, `443` for `wss`) so reverse proxies see standard
/// `Host` headers.
pub fn format_ws_url(scheme: &str, host: &str, port: u16, path: &str) -> String {
    let bare_host = host.trim_start_matches('[').trim_end_matches(']');
    let host_part = if bare_host.contains(':') {
        format!("[{bare_host}]")
    } else {
        bare_host.to_owned()
    };
    let default_port = if scheme.eq_ignore_ascii_case("wss") {
        443
    } else {
        80
    };
    if port == default_port {
        format!("{scheme}://{host_part}{path}")
    } else {
        format!("{scheme}://{host_part}:{port}{path}")
    }
}

/// Options for [`ws_connect`] and [`ws_connect_host`].
#[derive(Debug, Clone)]
pub struct WsConnectOptions<'a> {
    pub subprotocol: Option<&'a str>,
    pub connect_timeout: Duration,
    pub handshake_timeout: Option<Duration>,
    pub read_timeout: Option<Duration>,
    pub write_timeout: Option<Duration>,
    pub config: Option<WebSocketConfig>,
}

impl Default for WsConnectOptions<'_> {
    fn default() -> Self {
        Self {
            subprotocol: None,
            // Windows loopback refusal (WSAECONNREFUSED) can take just over 2s; keep
            // the default connect budget above that so a closed port reports `Refused`.
            connect_timeout: Duration::from_secs(5),
            handshake_timeout: Some(Duration::from_secs(10)),
            read_timeout: None,
            write_timeout: None,
            config: None,
        }
    }
}

/// Open a `ws://` or `wss://` WebSocket client connection to `url` with IPv6
/// handling, optional `Sec-WebSocket-Protocol`, and bounded connect/handshake/I/O
/// timeouts.
pub fn ws_connect(
    url: &str,
    opts: &WsConnectOptions<'_>,
) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, LinkFault> {
    let parsed = url::Url::parse(url).map_err(|e| LinkFault::Other(e.to_string()))?;
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| LinkFault::Other("missing WebSocket host".into()))?;
    let port = parsed.port_or_known_default().unwrap_or_else(|| {
        if parsed.scheme().eq_ignore_ascii_case("wss") {
            443
        } else {
            80
        }
    });
    let mut request = url.into_client_request().map_err(|e| fault_from_ws(&e))?;
    if let Some(proto) = opts.subprotocol {
        let value = HeaderValue::from_str(proto).map_err(|e| LinkFault::Other(e.to_string()))?;
        request
            .headers_mut()
            .insert("Sec-WebSocket-Protocol", value);
    }
    let io = |e: io::Error| LinkFault::from_io(&e);
    let stream = tcp_connect_timeout(host, port, opts.connect_timeout)?;
    stream
        .set_read_timeout(opts.handshake_timeout)
        .map_err(io)?;
    stream
        .set_write_timeout(opts.handshake_timeout)
        .map_err(io)?;
    let (socket, _) = tungstenite::client_tls_with_config(request, stream, opts.config, None)
        .map_err(fault_from_handshake)?;
    if let Some(tcp) = maybe_tls_tcp(socket.get_ref()) {
        if let Some(read_timeout) = opts.read_timeout {
            tcp.set_read_timeout(Some(read_timeout)).map_err(io)?;
        } else if opts.handshake_timeout.is_some() {
            tcp.set_read_timeout(None).map_err(io)?;
        }
        if let Some(write_timeout) = opts.write_timeout {
            tcp.set_write_timeout(Some(write_timeout)).map_err(io)?;
        } else if opts.handshake_timeout.is_some() {
            tcp.set_write_timeout(None).map_err(io)?;
        }
    }
    Ok(socket)
}

/// Convenience wrapper over [`ws_connect`] that builds the URL from
/// `(host, port, path, tls)`.
pub fn ws_connect_host(
    host: &str,
    port: u16,
    path: &str,
    tls: bool,
    opts: &WsConnectOptions<'_>,
) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, LinkFault> {
    let scheme = if tls { "wss" } else { "ws" };
    let url = format_ws_url(scheme, host, port, path);
    ws_connect(&url, opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use tungstenite::handshake::server::{Request, Response};

    #[test]
    fn format_ws_url_handles_ipv6_and_default_ports() {
        assert_eq!(
            format_ws_url("ws", "127.0.0.1", 80, "/api/chat"),
            "ws://127.0.0.1/api/chat"
        );
        assert_eq!(
            format_ws_url("wss", "example.com", 443, "/api/chat"),
            "wss://example.com/api/chat"
        );
        assert_eq!(format_ws_url("ws", "::1", 8080, "/"), "ws://[::1]:8080/");
        assert_eq!(format_ws_url("ws", "[::1]", 8080, "/"), "ws://[::1]:8080/");
    }

    #[test]
    fn ws_connect_falls_back_to_ipv4_localhost() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ipv4 loopback");
        let port = listener.local_addr().expect("local addr").port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut ws = tungstenite::accept(stream).expect("ws accept");
            let _ = ws.close(None);
        });
        let opts = WsConnectOptions {
            handshake_timeout: Some(Duration::from_secs(2)),
            read_timeout: Some(Duration::from_millis(100)),
            ..Default::default()
        };
        let socket = ws_connect_host("localhost", port, "/api/chat", false, &opts);
        assert!(socket.is_ok(), "ws_connect failed: {socket:?}");
        server.join().expect("server thread");
    }

    #[test]
    fn ws_connect_supports_ipv6_loopback() {
        let Ok(listener) = TcpListener::bind("[::1]:0") else {
            return;
        };
        let port = listener.local_addr().expect("local addr").port();
        let localhost_has_v6 = ("localhost", port)
            .to_socket_addrs()
            .is_ok_and(|addrs| addrs.into_iter().any(|addr| addr.is_ipv6()));
        let accepts = if localhost_has_v6 { 2 } else { 1 };
        let server = std::thread::spawn(move || {
            for _ in 0..accepts {
                let (stream, _) = listener.accept().expect("accept");
                let mut ws = tungstenite::accept(stream).expect("ws accept");
                let _ = ws.close(None);
            }
        });
        let opts = WsConnectOptions {
            handshake_timeout: Some(Duration::from_secs(2)),
            read_timeout: Some(Duration::from_millis(100)),
            ..Default::default()
        };
        let socket = ws_connect_host("::1", port, "/api/chat", false, &opts);
        assert!(socket.is_ok(), "ws_connect(::1) failed: {socket:?}");
        if localhost_has_v6 {
            let socket = ws_connect_host("localhost", port, "/api/chat", false, &opts);
            assert!(
                socket.is_ok(),
                "ws_connect(localhost->::1) failed: {socket:?}"
            );
        }
        server.join().expect("server thread");
    }

    #[test]
    #[allow(clippy::result_large_err)]
    fn ws_connect_sends_subprotocol_header() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept_hdr(stream, |req: &Request, mut res: Response| {
                let asked = req
                    .headers()
                    .get("Sec-WebSocket-Protocol")
                    .and_then(|v| v.to_str().ok());
                assert_eq!(asked, Some("test-proto"));
                res.headers_mut().insert(
                    "Sec-WebSocket-Protocol",
                    HeaderValue::from_static("test-proto"),
                );
                Ok(res)
            })
            .unwrap();
            let _ = ws.close(None);
        });
        let opts = WsConnectOptions {
            subprotocol: Some("test-proto"),
            handshake_timeout: Some(Duration::from_secs(2)),
            ..Default::default()
        };
        let socket = ws_connect_host("127.0.0.1", port, "", false, &opts);
        assert!(socket.is_ok(), "subprotocol connect failed: {socket:?}");
        server.join().unwrap();
    }

    #[test]
    fn ws_poller_wakes_immediately_on_notify() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let _ = ws.read();
        });
        let socket = ws_connect_host("127.0.0.1", port, "/", false, &WsConnectOptions::default())
            .unwrap();
        let mut poller = WsPoller::new().unwrap();
        let waker = poller.waker();
        let polled = poller.attach(socket).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            waker.wake();
        });
        let started = Instant::now();
        poller
            .wait_socket(&polled, Some(Duration::from_secs(5)))
            .unwrap();
        assert!(started.elapsed() < Duration::from_millis(500));
        drop(polled);
        drop(server);
    }
}
