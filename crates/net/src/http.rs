//! Unified `ureq` HTTP agent builder with proxy resolution, timeouts, and User-Agent.

use std::time::Duration;

use crate::proxy::resolve_network_proxy;

/// Standard `User-Agent` header sent by all NanaType HTTP requests.
pub const USER_AGENT: &str = concat!("NanaType/", env!("CARGO_PKG_VERSION"));

/// How transport proxy settings are resolved for an HTTP agent.
#[derive(Debug, Clone)]
pub enum ProxyMode<'a> {
    /// Resolve from user inputs, falling back to environment variables and
    /// Windows system proxy settings.
    Resolve(&'a [&'a str]),
    /// Use an explicit transport proxy (or `None` for a direct connection).
    Explicit(Option<ureq::Proxy>),
}

impl Default for ProxyMode<'_> {
    fn default() -> Self {
        Self::Resolve(&[])
    }
}

/// Configuration for [`build_agent`].
#[derive(Debug, Clone)]
pub struct HttpOptions<'a> {
    pub proxy: ProxyMode<'a>,
    pub timeout_connect: Option<Duration>,
    pub timeout_recv_response: Option<Duration>,
    pub timeout_recv_body: Option<Duration>,
    pub timeout_global: Option<Duration>,
    pub max_redirects: Option<u32>,
    pub http_status_as_error: bool,
    pub user_agent: &'a str,
}

impl Default for HttpOptions<'_> {
    fn default() -> Self {
        Self {
            proxy: ProxyMode::default(),
            timeout_connect: None,
            timeout_recv_response: None,
            timeout_recv_body: None,
            timeout_global: None,
            max_redirects: None,
            http_status_as_error: true,
            user_agent: USER_AGENT,
        }
    }
}

/// Build a `ureq::Agent` configured with proxy resolution, timeouts, redirect
/// policy, HTTP error handling, and `User-Agent`.
pub fn build_agent(opts: &HttpOptions<'_>) -> ureq::Agent {
    let proxy = match &opts.proxy {
        ProxyMode::Resolve(inputs) => resolve_network_proxy(inputs).transport_proxy,
        ProxyMode::Explicit(proxy) => proxy.clone(),
    };
    let mut builder = ureq::Agent::config_builder()
        .timeout_connect(opts.timeout_connect)
        .timeout_recv_response(opts.timeout_recv_response)
        .timeout_recv_body(opts.timeout_recv_body)
        .timeout_global(opts.timeout_global)
        .http_status_as_error(opts.http_status_as_error)
        .proxy(proxy)
        .user_agent(opts.user_agent);
    if let Some(redirects) = opts.max_redirects {
        builder = builder.max_redirects(redirects);
    }
    builder.build().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn build_agent_sends_nanatype_user_agent() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/ua", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .unwrap();
            req
        });
        let agent = build_agent(&HttpOptions {
            proxy: ProxyMode::Explicit(None),
            timeout_global: Some(Duration::from_secs(3)),
            ..Default::default()
        });
        let body = agent.get(&url).call().unwrap().body_mut().read_to_string().unwrap();
        assert_eq!(body, "ok");
        let req = server.join().unwrap();
        assert!(
            req.lines()
                .any(|l| l.eq_ignore_ascii_case(&format!("user-agent: {USER_AGENT}"))),
            "{req}"
        );
    }
}
