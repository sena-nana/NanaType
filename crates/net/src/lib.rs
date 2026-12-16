//! Shared networking primitives: WebSocket, stop signals,
//! reconnect/backoff helpers, reloadable HTTP client, SHA-256-verified
//! GitHub mirror downloads, and system proxy detection.

pub mod http;
pub mod mirror;
pub mod proxy;
pub mod ws;

pub use nanatype_model::LinkFault;
pub use nanatype_platform::sync::{
    AdaptiveIdle, EpochWorker, OwnedSocketGuard, ReconnectLoop, SocketGuard, StopSignal,
};
pub use ws::{
    PolledWs, PolledWsHandler, PolledWsRunner, WsConnectOptions, WsPoller, WsStep, WsWaker,
    fault_from_handshake, fault_from_ws, format_ws_url, maybe_tls_tcp, resolve_addrs_ipv4_first,
    tcp_connect_timeout, tls_has_buffered_read, ws_connect, ws_connect_host, ws_idle,
};
