//! Why a connection to another program (VTube Studio, an OSC receiver, a
//! WebSocket client) dropped or could not open.
//!
//! The clients report a [`LinkFault`] rather than a sentence, so the
//! interface can say it in the viewer's language. [`LinkFault::Other`] and
//! [`LinkFault::Remote`] keep words the program did not choose: the
//! system's message, or what the other program said.

use std::fmt;
use std::io;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkFault {
    /// Nothing listens at the address (the other program is not running).
    Refused,
    /// No answer in time.
    TimedOut,
    /// The other side closed or reset the connection.
    Closed,
    /// The port to listen on is taken by another program.
    PortInUse(u16),
    /// The host name does not resolve.
    Unresolved(String),
    /// The connection stayed open but nothing arrived for too long.
    Silent,
    /// The other program turned the connection down for a wrong or missing
    /// token (HTTP 401 on the handshake).
    Unauthorized,
    /// The other program refused a request, in its own words.
    Remote(String),
    /// Anything else, as the system put it.
    Other(String),
}

impl LinkFault {
    /// The fault behind an I/O error.
    pub fn from_io(e: &io::Error) -> Self {
        use io::ErrorKind as K;
        match e.kind() {
            K::ConnectionRefused => Self::Refused,
            K::TimedOut | K::WouldBlock => Self::TimedOut,
            K::ConnectionReset
            | K::ConnectionAborted
            | K::BrokenPipe
            | K::UnexpectedEof
            | K::NotConnected => Self::Closed,
            _ => Self::Other(e.to_string()),
        }
    }
}

#[cfg(feature = "ws")]
impl LinkFault {
    /// The fault behind a WebSocket error.
    pub fn from_ws(e: &tungstenite::Error) -> Self {
        match e {
            tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
                Self::Closed
            }
            tungstenite::Error::Io(io) => Self::from_io(io),
            tungstenite::Error::Http(response) if response.status().as_u16() == 401 => {
                Self::Unauthorized
            }
            other => Self::Other(other.to_string()),
        }
    }

    /// The fault behind a failed WebSocket handshake on a blocking stream,
    /// where an interrupted handshake means its read timed out.
    pub fn from_handshake<R: tungstenite::handshake::HandshakeRole>(
        e: tungstenite::HandshakeError<R>,
    ) -> Self {
        match e {
            tungstenite::HandshakeError::Failure(e) => Self::from_ws(&e),
            tungstenite::HandshakeError::Interrupted(_) => Self::TimedOut,
        }
    }
}

/// A WebSocket read that timed out: nothing arrived yet.
#[cfg(feature = "ws")]
pub fn ws_idle(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(
        io.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    ))
}

/// Underlying `TcpStream` of a plain or rustls WebSocket stream.
#[cfg(feature = "ws")]
pub fn maybe_tls_tcp(
    stream: &tungstenite::stream::MaybeTlsStream<std::net::TcpStream>,
) -> Option<&std::net::TcpStream> {
    match stream {
        tungstenite::stream::MaybeTlsStream::Plain(s) => Some(s),
        tungstenite::stream::MaybeTlsStream::Rustls(s) => Some(&s.sock),
        _ => None,
    }
}

/// Cancellation signal shared between a handle thread and a blocking socket worker.
#[cfg(feature = "ws")]
pub struct StopSignal {
    stopped: std::sync::atomic::AtomicBool,
    wake: std::sync::Condvar,
    socket: std::sync::Mutex<Option<std::net::TcpStream>>,
}

/// Clears the active socket slot when dropped so a stopped handle does not hold a closed socket.
#[cfg(feature = "ws")]
pub struct SocketGuard<'a>(&'a StopSignal);

#[cfg(feature = "ws")]
impl Drop for SocketGuard<'_> {
    fn drop(&mut self) {
        *self.0.socket.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Owned [`SocketGuard`] variant for workers holding `&Arc<StopSignal>` across `&mut self` calls.
#[cfg(feature = "ws")]
pub struct OwnedSocketGuard(std::sync::Arc<StopSignal>);

#[cfg(feature = "ws")]
impl Drop for OwnedSocketGuard {
    fn drop(&mut self) {
        *self.0.socket.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(feature = "ws")]
impl StopSignal {
    pub fn new() -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            stopped: std::sync::atomic::AtomicBool::new(false),
            wake: std::sync::Condvar::new(),
            socket: std::sync::Mutex::new(None),
        })
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Release);
        let stream = self
            .socket
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|s| s.try_clone().ok());
        if let Some(stream) = stream {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        self.wake.notify_all();
    }

    pub fn attach(&self, stream: Option<std::net::TcpStream>) -> SocketGuard<'_> {
        self.attach_slot(stream);
        SocketGuard(self)
    }

    pub fn attach_owned(
        self: &std::sync::Arc<Self>,
        stream: Option<std::net::TcpStream>,
    ) -> OwnedSocketGuard {
        self.attach_slot(stream);
        OwnedSocketGuard(std::sync::Arc::clone(self))
    }

    fn attach_slot(&self, stream: Option<std::net::TcpStream>) {
        let mut slot = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_stopped() {
            if let Some(stream) = stream {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        } else {
            *slot = stream;
        }
    }

    /// Sleep for `duration`, waking early if cancelled. Returns `true` if stopped.
    pub fn wait(&self, duration: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + duration;
        let mut guard = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        while !self.is_stopped() {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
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

/// Connect to the first reachable address resolved from `(host, port)`,
/// trying IPv4 addresses before IPv6 and waiting up to `timeout` per address.
pub fn tcp_connect_timeout(
    host: &str,
    port: u16,
    timeout: std::time::Duration,
) -> Result<std::net::TcpStream, LinkFault> {
    use std::net::{TcpStream, ToSocketAddrs};
    let unresolved = || LinkFault::Unresolved(host.to_owned());
    let mut addrs: Vec<_> = (host, port)
        .to_socket_addrs()
        .map_err(|_| unresolved())?
        .collect();
    if addrs.is_empty() {
        return Err(unresolved());
    }
    // Prefer IPv4 first: Windows resolves `localhost` to `[::1]` ahead of
    // `127.0.0.1` and stalls ~2s before refusing an IPv4-only server.
    addrs.sort_by_key(|a| a.is_ipv6());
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

/// Open a plain `ws://host:port{path}` client. The handshake reads with
/// `handshake_timeout` (none blocks); the socket then reads with
/// `read_timeout`, so a session loop can poll between frames.
#[cfg(feature = "ws")]
pub fn ws_connect(
    host: &str,
    port: u16,
    path: &str,
    handshake_timeout: Option<std::time::Duration>,
    read_timeout: std::time::Duration,
) -> Result<tungstenite::WebSocket<std::net::TcpStream>, LinkFault> {
    let io = |e: io::Error| LinkFault::from_io(&e);
    // Windows loopback refusal (WSAECONNREFUSED) can take just over 2s; keep
    // the connect budget above that so a closed port reports `Refused`.
    let stream = tcp_connect_timeout(host, port, std::time::Duration::from_secs(5))?;
    stream.set_read_timeout(handshake_timeout).map_err(io)?;
    let url = if host.contains(':') && !host.starts_with('[') {
        format!("ws://[{host}]:{port}{path}")
    } else {
        format!("ws://{host}:{port}{path}")
    };
    let (socket, _) = tungstenite::client(url, stream).map_err(LinkFault::from_handshake)?;
    socket
        .get_ref()
        .set_read_timeout(Some(read_timeout))
        .map_err(io)?;
    Ok(socket)
}

/// English, for logs and tests; the interface translates the fault.
impl fmt::Display for LinkFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("connection refused"),
            Self::TimedOut => f.write_str("timed out"),
            Self::Closed => f.write_str("connection closed"),
            Self::PortInUse(port) => write!(f, "port {port} is in use"),
            Self::Unresolved(host) => write!(f, "cannot resolve {host}"),
            Self::Silent => f.write_str("no data for too long"),
            Self::Unauthorized => f.write_str("token rejected"),
            Self::Remote(message) | Self::Other(message) => f.write_str(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_errors_map_to_faults_the_interface_can_name() {
        let e = |k| io::Error::new(k, "x");
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::ConnectionRefused)),
            LinkFault::Refused
        );
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::TimedOut)),
            LinkFault::TimedOut
        );
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::ConnectionReset)),
            LinkFault::Closed
        );
        assert_eq!(
            LinkFault::from_io(&e(io::ErrorKind::PermissionDenied)),
            LinkFault::Other("x".into())
        );
    }

    #[cfg(feature = "ws")]
    #[test]
    fn ws_connect_falls_back_to_ipv4_localhost() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ipv4 loopback");
        let port = listener.local_addr().expect("local addr").port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().expect("accept");
            let mut ws = tungstenite::accept(stream).expect("ws accept");
            let _ = ws.close(None);
        });
        let socket = ws_connect(
            "localhost",
            port,
            "/api/chat",
            Some(std::time::Duration::from_secs(2)),
            std::time::Duration::from_millis(100),
        );
        assert!(socket.is_ok(), "ws_connect failed: {socket:?}");
        server.join().expect("server thread");
    }

    #[cfg(feature = "ws")]
    #[test]
    fn ws_connect_supports_ipv6_loopback() {
        use std::net::ToSocketAddrs;
        let Ok(listener) = std::net::TcpListener::bind("[::1]:0") else {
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
        let socket = ws_connect(
            "::1",
            port,
            "/api/chat",
            Some(std::time::Duration::from_secs(2)),
            std::time::Duration::from_millis(100),
        );
        assert!(socket.is_ok(), "ws_connect(::1) failed: {socket:?}");
        if localhost_has_v6 {
            let socket = ws_connect(
                "localhost",
                port,
                "/api/chat",
                Some(std::time::Duration::from_secs(2)),
                std::time::Duration::from_millis(100),
            );
            assert!(
                socket.is_ok(),
                "ws_connect(localhost->::1) failed: {socket:?}"
            );
        }
        server.join().expect("server thread");
    }
}
