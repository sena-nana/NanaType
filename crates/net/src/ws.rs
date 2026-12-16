//! WebSocket connections (plain and TLS), IPv6 formatting, fault mapping,
//! non-blocking OS-polled WebSocket runners, and cancellation-aware socket guards.

use std::io;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

use nanatype_model::LinkFault;
pub use nanatype_platform::sync::{
    EpochWorker, OwnedSocketGuard, ReconnectLoop, SocketGuard, StopSignal,
};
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
            write_pending: false,
        })
    }

    /// Wait until `conn` has readable I/O (and writable readiness when writes hit
    /// `WouldBlock`), buffered TLS plaintext, a waker notification, or `timeout` elapses.
    pub fn wait_socket(&mut self, conn: &PolledWs, timeout: Option<Duration>) -> io::Result<()> {
        if conn.has_buffered_read() {
            return Ok(());
        }
        if conn.registered
            && let Some(tcp) = maybe_tls_tcp(conn.socket.get_ref())
        {
            let event = if conn.write_pending {
                polling::Event::all(SOCKET_KEY)
            } else {
                polling::Event::readable(SOCKET_KEY)
            };
            self.poller.modify(tcp, event)?;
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
    write_pending: bool,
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

    pub fn write_pending(&self) -> bool {
        self.write_pending
    }

    pub fn set_write_pending(&mut self, pending: bool) {
        self.write_pending = pending;
    }

    /// Send `msg` on a non-blocking WebSocket, marking `write_pending` when
    /// socket buffers return `WouldBlock`/`TimedOut` so [`WsPoller::wait_socket`]
    /// registers writable readiness.
    pub fn send_or_queue(&mut self, msg: Message) -> Result<(), tungstenite::Error> {
        match self.socket.send(msg) {
            Ok(()) => {
                self.write_pending = false;
                Ok(())
            }
            Err(e) if ws_idle(&e) => {
                self.write_pending = true;
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Flush buffered WebSocket frames on a non-blocking stream, keeping
    /// `write_pending` armed across `WouldBlock`/`TimedOut` until completely flushed.
    pub fn flush_nonblocking(&mut self) -> Result<(), tungstenite::Error> {
        match self.socket.flush() {
            Ok(()) => {
                self.write_pending = false;
                Ok(())
            }
            Err(e) if ws_idle(&e) => {
                self.write_pending = true;
                Ok(())
            }
            Err(e) => Err(e),
        }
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

/// Running worker handle state pairing a command/payload `state` with its
/// [`WsWaker`] so dropping or replacing an epoch wakes the sleeping poller.
pub struct PolledState<T = ()> {
    pub waker: WsWaker,
    pub state: T,
}

impl<T> Drop for PolledState<T> {
    fn drop(&mut self) {
        self.waker.wake();
    }
}

/// Connection outcome returned by [`PolledWsHandler::connect`].
pub enum WsConnect {
    Connected(Box<PolledWs>),
    Retry(LinkFault),
    Stop,
}

/// Control step returned by [`PolledWsHandler`] session callbacks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsStep {
    Continue,
    Disconnect(LinkFault),
    Stop,
}

/// Session lifecycle callbacks driven by [`PolledWsRunner`].
pub trait PolledWsHandler {
    /// Wait between reconnect attempts, returning `true` to retry or `false` to exit.
    fn wait_reconnect(&mut self, delay: Duration, stop: &StopSignal) -> bool {
        !stop.wait(delay)
    }

    /// Open and handshake a non-blocking WebSocket attached via `poller`.
    fn connect(&mut self, poller: &mut WsPoller, stop: &StopSignal) -> WsConnect;

    /// Invoked once right after [`Self::connect`] returns [`WsConnect::Connected`].
    fn on_connected(&mut self, _ws: &mut PolledWs) -> Result<(), LinkFault> {
        Ok(())
    }

    /// Drain incoming commands and fire due timers before reading frames.
    fn poll_tick(&mut self, ws: &mut PolledWs) -> Result<WsStep, LinkFault>;

    /// Handle one decoded incoming WebSocket frame from the server.
    fn on_message(
        &mut self,
        _ws: &mut PolledWs,
        _msg: Message,
    ) -> Result<Option<WsStep>, LinkFault> {
        Ok(None)
    }

    /// Next poll timeout, evaluated AFTER draining incoming frames so deadlines
    /// armed by [`Self::on_message`] or [`Self::poll_tick`] both take effect.
    fn poll_timeout(&self) -> Option<Duration> {
        None
    }

    /// Called once when a connected session or handshake drops with `fault`
    /// before reconnect backoff runs.
    fn on_disconnected(&mut self, _fault: &LinkFault) {}

    /// Override reconnect delay if the handler wants a non-default pause (e.g.
    /// forced immediate retry on user command). Returning `None` uses `ReconnectLoop`.
    fn override_retry_delay(&mut self) -> Option<Duration> {
        None
    }
}

/// Unified WebSocket session runner combining [`EpochWorker`], [`StopSignal`],
/// [`ReconnectLoop`], and [`WsPoller`] (including write-`WouldBlock` writable readiness).
pub struct PolledWsRunner {
    stop: Arc<StopSignal>,
    poller: WsPoller,
    reconnect: ReconnectLoop,
}

impl PolledWsRunner {
    pub fn new(stop: Arc<StopSignal>, poller: WsPoller, reconnect: ReconnectLoop) -> Self {
        Self {
            stop,
            poller,
            reconnect,
        }
    }

    pub fn poller_waker(&self) -> WsWaker {
        self.poller.waker()
    }

    /// Spawn a background worker inside an [`EpochWorker`], cancelling and waking
    /// the prior epoch before starting `thread_name`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_epoch<C, E, U, T, H>(
        worker: &mut EpochWorker<C, E, PolledState<T>>,
        config: Option<C>,
        thread_name: &'static str,
        reconnect: ReconnectLoop,
        stamp: fn(u64, U) -> E,
        on_stop: impl FnOnce(&Box<dyn Fn(U) + Send>),
        build: impl FnOnce(C, Arc<StopSignal>, WsWaker, Box<dyn Fn(U) + Send>) -> (T, H),
    ) where
        C: Clone + PartialEq,
        E: 'static,
        U: 'static,
        H: PolledWsHandler + Send + 'static,
    {
        worker.set(config, stamp, on_stop, move |cfg, stop, emit| {
            let poller = WsPoller::new().expect("create polled ws poller");
            let waker = poller.waker();
            let (state, mut handler) = build(cfg, Arc::clone(&stop), waker.clone(), emit);
            let mut runner = Self::new(stop, poller, reconnect);
            std::thread::Builder::new()
                .name(thread_name.into())
                .spawn(move || runner.run(&mut handler))
                .unwrap_or_else(|e| panic!("spawn {thread_name}: {e}"));
            PolledState { waker, state }
        });
    }

    /// Stop an active [`EpochWorker`] cleanly, invoking `on_stop` with the new epoch.
    pub fn stop_epoch<C, E, U, T>(
        worker: &mut EpochWorker<C, E, PolledState<T>>,
        stamp: fn(u64, U) -> E,
        on_stop: impl FnOnce(&Box<dyn Fn(U) + Send>),
    ) where
        C: Clone + PartialEq,
        E: 'static,
        U: 'static,
    {
        worker.set(None, stamp, on_stop, |_, _, _| {
            unreachable!("config is None when stopping epoch worker")
        });
    }

    /// Drive connect, poll/read/flush, and reconnect backoff until stopped.
    pub fn run(&mut self, handler: &mut impl PolledWsHandler) {
        while !self.stop.is_stopped() {
            let mut socket = match handler.connect(&mut self.poller, &self.stop) {
                WsConnect::Connected(ws) => {
                    self.reconnect.reset();
                    *ws
                }
                WsConnect::Retry(fault) => {
                    if self.stop.is_stopped() {
                        return;
                    }
                    handler.on_disconnected(&fault);
                    if !self.wait_backoff(handler) {
                        return;
                    }
                    continue;
                }
                WsConnect::Stop => return,
            };

            let _socket_guard = self.stop.attach_owned(
                maybe_tls_tcp(socket.socket().get_ref()).and_then(|s| s.try_clone().ok()),
            );

            if let Err(fault) = handler.on_connected(&mut socket) {
                close_gracefully(socket.socket_mut());
                drop(_socket_guard);
                if self.stop.is_stopped() {
                    return;
                }
                handler.on_disconnected(&fault);
                if !self.wait_backoff(handler) {
                    return;
                }
                continue;
            }

            let session_end = self.drive_session(&mut socket, handler);
            close_gracefully(socket.socket_mut());
            drop(socket);
            drop(_socket_guard);

            match session_end {
                WsStep::Stop => return,
                WsStep::Disconnect(fault) => {
                    if self.stop.is_stopped() {
                        return;
                    }
                    handler.on_disconnected(&fault);
                    if !self.wait_backoff(handler) {
                        return;
                    }
                }
                WsStep::Continue => {}
            }
        }
    }

    fn wait_backoff(&mut self, handler: &mut impl PolledWsHandler) -> bool {
        let default_delay = self.reconnect.next_delay();
        let delay = handler.override_retry_delay().unwrap_or(default_delay);
        handler.wait_reconnect(delay, &self.stop)
    }

    fn drive_session(&mut self, ws: &mut PolledWs, handler: &mut impl PolledWsHandler) -> WsStep {
        loop {
            if self.stop.is_stopped() {
                return WsStep::Stop;
            }
            match handler.poll_tick(ws) {
                Ok(WsStep::Continue) => {}
                Ok(stop_or_disconnect) => return stop_or_disconnect,
                Err(fault) => return WsStep::Disconnect(fault),
            }
            if self.stop.is_stopped() {
                return WsStep::Stop;
            }
            if let Err(e) = ws.flush_nonblocking() {
                return if self.stop.is_stopped() {
                    WsStep::Stop
                } else {
                    WsStep::Disconnect(fault_from_ws(&e))
                };
            }
            loop {
                match ws.socket_mut().read() {
                    Ok(msg) => match handler.on_message(ws, msg) {
                        Ok(Some(WsStep::Stop)) => return WsStep::Stop,
                        Ok(Some(WsStep::Disconnect(fault))) => {
                            return WsStep::Disconnect(fault);
                        }
                        Ok(Some(WsStep::Continue)) | Ok(None) => {}
                        Err(fault) => return WsStep::Disconnect(fault),
                    },
                    Err(e) if ws_idle(&e) => break,
                    Err(e) => {
                        return if self.stop.is_stopped() {
                            WsStep::Stop
                        } else {
                            WsStep::Disconnect(fault_from_ws(&e))
                        };
                    }
                }
            }
            if self.stop.is_stopped() {
                return WsStep::Stop;
            }
            if let Err(e) = ws.flush_nonblocking() {
                return if self.stop.is_stopped() {
                    WsStep::Stop
                } else {
                    WsStep::Disconnect(fault_from_ws(&e))
                };
            }
            let timeout = handler.poll_timeout();
            if let Err(e) = self.poller.wait_socket(ws, timeout) {
                return if self.stop.is_stopped() {
                    WsStep::Stop
                } else {
                    WsStep::Disconnect(LinkFault::from_io(&e))
                };
            }
        }
    }
}

fn close_gracefully(socket: &mut WebSocket<MaybeTlsStream<TcpStream>>) {
    let _ = socket.close(None);
    let _ = socket.flush();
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
        let socket =
            ws_connect_host("127.0.0.1", port, "/", false, &WsConnectOptions::default()).unwrap();
        let mut poller = WsPoller::new().unwrap();
        let waker = poller.waker();
        let polled = poller.attach(socket).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            waker.wake();
        });
        let started = std::time::Instant::now();
        poller
            .wait_socket(&polled, Some(Duration::from_secs(5)))
            .unwrap();
        assert!(started.elapsed() < Duration::from_millis(500));
        drop(polled);
        drop(server);
    }

    #[test]
    fn ws_poller_wakes_immediately_when_write_pending_and_rearms_readable() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let _server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let _ = ws.read();
        });
        let socket =
            ws_connect_host("127.0.0.1", port, "/", false, &WsConnectOptions::default()).unwrap();
        let mut poller = WsPoller::new().unwrap();
        let mut polled = poller.attach(socket).unwrap();

        // With `write_pending = true`, wait_socket registers `Event::all` (readable + writable),
        // waking immediately without needing incoming server data or a short timeout.
        polled.set_write_pending(true);
        let started = std::time::Instant::now();
        poller.wait_socket(&polled, None).unwrap();
        assert!(started.elapsed() < Duration::from_millis(500));

        // Flushing clears `write_pending`, returning `wait_socket` to readable-only polling.
        polled.flush_nonblocking().unwrap();
        assert!(!polled.write_pending());
    }

    #[test]
    fn polled_ws_runner_drives_epoch_reconnect_and_stop() {
        use std::sync::{Mutex, mpsc};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            // Session 1: accept, echo one text message, close.
            let (s1, _) = listener.accept().unwrap();
            let mut ws1 = tungstenite::accept(s1).unwrap();
            ws1.send(Message::Text("hello-1".into())).unwrap();
            let _ = ws1.close(None);
            drop(ws1);

            // Session 2: accept, send second text message, hold until closed.
            let (s2, _) = listener.accept().unwrap();
            let mut ws2 = tungstenite::accept(s2).unwrap();
            ws2.send(Message::Text("hello-2".into())).unwrap();
            let _ = ws2.read();
        });

        struct TestHandler {
            port: u16,
            emit: Box<dyn Fn(String) + Send>,
        }

        impl PolledWsHandler for TestHandler {
            fn connect(&mut self, poller: &mut WsPoller, _stop: &StopSignal) -> WsConnect {
                match ws_connect_host(
                    "127.0.0.1",
                    self.port,
                    "/",
                    false,
                    &WsConnectOptions::default(),
                ) {
                    Ok(ws) => match poller.attach(ws) {
                        Ok(p) => WsConnect::Connected(Box::new(p)),
                        Err(e) => WsConnect::Retry(LinkFault::from_io(&e)),
                    },
                    Err(e) => WsConnect::Retry(e),
                }
            }

            fn poll_tick(&mut self, _ws: &mut PolledWs) -> Result<WsStep, LinkFault> {
                Ok(WsStep::Continue)
            }

            fn poll_timeout(&self) -> Option<Duration> {
                Some(Duration::from_millis(50))
            }

            fn on_message(
                &mut self,
                _ws: &mut PolledWs,
                msg: Message,
            ) -> Result<Option<WsStep>, LinkFault> {
                if let Message::Text(t) = msg {
                    (self.emit)(t.to_string());
                }
                Ok(None)
            }
        }

        let (tx, rx) = mpsc::channel();
        let tx = Arc::new(Mutex::new(tx));
        let mut epoch: EpochWorker<u16, (u64, String), PolledState<()>> =
            EpochWorker::new(move |ev| {
                let _ = tx.lock().unwrap().send(ev);
            });

        PolledWsRunner::spawn_epoch(
            &mut epoch,
            Some(port),
            "nanatype-test-ws-runner",
            ReconnectLoop::fixed(Duration::from_millis(20)),
            |ep, msg| (ep, msg),
            |_| {},
            |cfg, _stop, _waker, emit| ((), TestHandler { port: cfg, emit }),
        );

        let mut got = Vec::new();
        for _ in 0..2 {
            got.push(rx.recv_timeout(Duration::from_secs(3)).unwrap());
        }
        assert_eq!(got, vec![(1, "hello-1".into()), (1, "hello-2".into())]);

        PolledWsRunner::stop_epoch(
            &mut epoch,
            |ep, msg| (ep, msg),
            |emit| emit("stopped".into()),
        );
        let stopped = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(stopped, (2, "stopped".into()));
        let _ = server.join();
    }
}
