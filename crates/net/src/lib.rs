//! Shared networking primitives: WebSocket connections, stop signals,
//! reconnect/backoff helpers, SHA-256-verified GitHub mirror downloads,
//! and Windows system proxy detection.

pub mod backoff;
pub mod http;
pub mod mirror;
pub mod proxy;
pub mod ws;

pub use backoff::{AdaptiveIdle, ReconnectLoop};
pub use nanatype_model::LinkFault;
pub use ws::{
    EpochWorker, OwnedSocketGuard, PolledWs, SocketGuard, StopSignal, WsConnectOptions, WsPoller,
    WsWaker, fault_from_handshake, fault_from_ws, format_ws_url, maybe_tls_tcp,
    resolve_addrs_ipv4_first, tcp_connect_timeout, tls_has_buffered_read, ws_connect,
    ws_connect_host, ws_idle,
};
