//! Reloadable `ureq` HTTP client with proxy-epoch tracking, SSRF URL policy,
//! bounded body reads, and per-call redirect control.

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::sync::RwLock;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use url::Host;

use crate::proxy::resolve_proxy_with_key;

/// Standard `User-Agent` header sent by all NanaType HTTP requests.
pub const USER_AGENT: &str = concat!("NanaType/", env!("CARGO_PKG_VERSION"));

/// Per-request redirect behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectPolicy {
    Follow(u32),
    None,
}

impl Default for RedirectPolicy {
    fn default() -> Self {
        Self::Follow(5)
    }
}

/// URL safety policy enforced before issuing (and while following redirects for) HTTP requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UrlPolicy {
    #[default]
    Any,
    /// Require `https://` with no embedded credentials, no localhost/internal domains,
    /// and no non-public/loopback/private/link-local/CGNAT IP addresses (including redirect targets).
    PublicHttpsOnly,
}

/// How transport proxy settings are resolved for [`HttpClient`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxySource {
    Resolve {
        inputs: Vec<String>,
        use_system_proxy: bool,
    },
    Direct,
}

impl Default for ProxySource {
    fn default() -> Self {
        Self::Resolve {
            inputs: Vec::new(),
            use_system_proxy: true,
        }
    }
}

/// Configuration for [`HttpClient`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpClientOptions {
    pub proxy: ProxySource,
    pub timeout_connect: Option<Duration>,
    pub timeout_recv_response: Option<Duration>,
    pub timeout_recv_body: Option<Duration>,
    pub timeout_global: Option<Duration>,
    pub default_redirects: RedirectPolicy,
    pub http_status_as_error: bool,
    pub user_agent: String,
}

impl Default for HttpClientOptions {
    fn default() -> Self {
        Self {
            proxy: ProxySource::default(),
            timeout_connect: None,
            timeout_recv_response: None,
            timeout_recv_body: None,
            timeout_global: None,
            default_redirects: RedirectPolicy::default(),
            http_status_as_error: true,
            user_agent: USER_AGENT.to_owned(),
        }
    }
}

/// Buffered HTTP response metadata + body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    pub body: Vec<u8>,
}

/// Error produced by [`HttpClient`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    InvalidUrl(String),
    BlockedUrl(String),
    TooManyRedirects,
    Status { status: u16, message: String },
    Transport(String),
    TooLarge(u64),
    Decode(String),
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUrl(msg) => write!(f, "invalid URL: {msg}"),
            Self::BlockedUrl(msg) => write!(f, "blocked URL: {msg}"),
            Self::TooManyRedirects => f.write_str("too many redirects"),
            Self::Status { status, message } => write!(f, "HTTP {status}: {message}"),
            Self::Transport(msg) => f.write_str(msg),
            Self::TooLarge(limit) => write!(f, "response exceeded {limit} byte limit"),
            Self::Decode(msg) => write!(f, "decode error: {msg}"),
        }
    }
}

impl std::error::Error for HttpError {}

struct ClientState {
    options: HttpClientOptions,
    proxy_key: Option<String>,
    has_transport_proxy: bool,
    epoch: u64,
    agent: ureq::Agent,
}

/// Thread-safe, proxy-reloadable HTTP client backed by `ureq::Agent`.
pub struct HttpClient {
    inner: RwLock<ClientState>,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new(HttpClientOptions::default())
    }
}

impl HttpClient {
    /// Construct a new client from `options`.
    pub fn new(options: HttpClientOptions) -> Self {
        let (proxy_key, proxy) = resolve_source(&options.proxy);
        let has_transport_proxy = proxy.is_some();
        let agent = build_ureq_agent(&options, proxy);
        Self {
            inner: RwLock::new(ClientState {
                options,
                proxy_key,
                has_transport_proxy,
                epoch: 0,
                agent,
            }),
        }
    }

    /// Monotonic configuration epoch incremented whenever proxy or options change.
    pub fn epoch(&self) -> u64 {
        self.inner.read().unwrap_or_else(|e| e.into_inner()).epoch
    }

    /// Rebuild the underlying `ureq::Agent` only if `proxy` resolves differently
    /// or `options` changed, returning `true` when reloaded.
    pub fn reload_proxy(&self, proxy_source: ProxySource) -> bool {
        let mut next = self
            .inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .options
            .clone();
        next.proxy = proxy_source;
        self.reconfigure(next)
    }

    /// Reconfigure options and proxy source, rebuilding the `ureq::Agent` only
    /// when effective settings changed.
    pub fn reconfigure(&self, options: HttpClientOptions) -> bool {
        let (proxy_key, proxy) = resolve_source(&options.proxy);
        {
            let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
            if guard.options == options && guard.proxy_key == proxy_key {
                return false;
            }
        }
        let has_transport_proxy = proxy.is_some();
        let agent = build_ureq_agent(&options, proxy);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.options = options;
        guard.proxy_key = proxy_key;
        guard.has_transport_proxy = has_transport_proxy;
        guard.epoch = guard.epoch.saturating_add(1);
        guard.agent = agent;
        true
    }

    /// Issue a `GET` request returning bounded body bytes.
    pub fn get_bytes_limited(
        &self,
        url: &str,
        max_bytes: u64,
        headers: &[(&str, &str)],
        redirects: RedirectPolicy,
        url_policy: UrlPolicy,
    ) -> Result<Vec<u8>, HttpError> {
        Ok(self
            .request_bytes(
                Method::Get,
                url,
                None,
                max_bytes,
                headers,
                Some(redirects),
                url_policy,
            )?
            .body)
    }

    /// Issue a `GET` request returning status, headers metadata, and bounded body bytes.
    pub fn get_response_limited(
        &self,
        url: &str,
        max_bytes: u64,
        headers: &[(&str, &str)],
        redirects: RedirectPolicy,
        url_policy: UrlPolicy,
    ) -> Result<HttpResponse, HttpError> {
        self.request_bytes(
            Method::Get,
            url,
            None,
            max_bytes,
            headers,
            Some(redirects),
            url_policy,
        )
    }

    /// Issue a `GET` request and JSON-deserialize the bounded response body.
    pub fn get_json<T: DeserializeOwned>(
        &self,
        url: &str,
        max_bytes: u64,
        headers: &[(&str, &str)],
        url_policy: UrlPolicy,
    ) -> Result<T, HttpError> {
        let bytes = self.get_bytes_limited(
            url,
            max_bytes,
            headers,
            self.default_redirects(),
            url_policy,
        )?;
        serde_json::from_slice(&bytes).map_err(|e| HttpError::Decode(e.to_string()))
    }

    /// Issue a JSON `POST` request and JSON-deserialize the response body.
    pub fn post_json<T: DeserializeOwned>(
        &self,
        url: &str,
        body: &impl Serialize,
        max_bytes: u64,
        headers: &[(&str, &str)],
        url_policy: UrlPolicy,
    ) -> Result<T, HttpError> {
        let resp = self.post_json_raw(url, body, max_bytes, headers, None, url_policy)?;
        serde_json::from_slice(&resp.body).map_err(|e| HttpError::Decode(e.to_string()))
    }

    /// Issue a JSON `POST` request returning raw status and body bytes (e.g. for APIs inspecting non-2xx JSON errors).
    pub fn post_json_raw(
        &self,
        url: &str,
        body: &impl Serialize,
        max_bytes: u64,
        headers: &[(&str, &str)],
        redirects: Option<RedirectPolicy>,
        url_policy: UrlPolicy,
    ) -> Result<HttpResponse, HttpError> {
        let encoded = serde_json::to_vec(body).map_err(|e| HttpError::Decode(e.to_string()))?;
        let mut all_headers = Vec::with_capacity(headers.len() + 1);
        all_headers.extend_from_slice(headers);
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            all_headers.push(("Content-Type", "application/json"));
        }
        self.request_bytes(
            Method::Post,
            url,
            Some(&encoded),
            max_bytes,
            &all_headers,
            redirects,
            url_policy,
        )
    }

    /// Issue an `application/x-www-form-urlencoded` `POST` request and JSON-deserialize the response.
    pub fn post_form<T: DeserializeOwned>(
        &self,
        url: &str,
        form: &[(&str, &str)],
        max_bytes: u64,
        headers: &[(&str, &str)],
        url_policy: UrlPolicy,
    ) -> Result<T, HttpError> {
        let resp = self.post_form_raw(url, form, max_bytes, headers, None, url_policy)?;
        serde_json::from_slice(&resp.body).map_err(|e| HttpError::Decode(e.to_string()))
    }

    /// Issue an `application/x-www-form-urlencoded` `POST` returning raw status and body bytes.
    pub fn post_form_raw(
        &self,
        url: &str,
        form: &[(&str, &str)],
        max_bytes: u64,
        headers: &[(&str, &str)],
        redirects: Option<RedirectPolicy>,
        url_policy: UrlPolicy,
    ) -> Result<HttpResponse, HttpError> {
        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        let mut all_headers = Vec::with_capacity(headers.len() + 1);
        all_headers.extend_from_slice(headers);
        if !headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            all_headers.push(("Content-Type", "application/x-www-form-urlencoded"));
        }
        self.request_bytes(
            Method::Post,
            url,
            Some(encoded.as_bytes()),
            max_bytes,
            &all_headers,
            redirects,
            url_policy,
        )
    }

    fn default_redirects(&self) -> RedirectPolicy {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .options
            .default_redirects
    }

    #[allow(clippy::too_many_arguments)]
    fn request_bytes(
        &self,
        method: Method,
        url: &str,
        body: Option<&[u8]>,
        max_bytes: u64,
        headers: &[(&str, &str)],
        redirects_override: Option<RedirectPolicy>,
        url_policy: UrlPolicy,
    ) -> Result<HttpResponse, HttpError> {
        let (agent, default_redirects, http_status_as_error, has_proxy) = {
            let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
            (
                guard.agent.clone(),
                guard.options.default_redirects,
                guard.options.http_status_as_error,
                guard.has_transport_proxy,
            )
        };
        let redirects = redirects_override.unwrap_or(default_redirects);
        let mut current_url = validate_url_policy(url, url_policy)?;
        if url_policy == UrlPolicy::PublicHttpsOnly && !has_proxy {
            check_resolved_public_ips(&current_url)?;
        }

        // For `PublicHttpsOnly`, disable ureq's automatic redirect following so every
        // hop goes through SSRF validation before connecting.
        if url_policy == UrlPolicy::Any {
            let max_redir = match redirects {
                RedirectPolicy::Follow(n) => n,
                RedirectPolicy::None => 0,
            };
            let resp = execute_single(
                &agent,
                method,
                current_url.as_str(),
                body,
                headers,
                max_redir,
                http_status_as_error,
            )?;
            return read_limited_response(resp, max_bytes);
        }

        let max_hops = match redirects {
            RedirectPolicy::Follow(n) => n,
            RedirectPolicy::None => 0,
        };
        let initial_origin = origin_tuple(&current_url);
        let mut cur_method = method;
        let mut cur_body = body;

        for hop in 0..=max_hops {
            let same_origin = origin_tuple(&current_url) == initial_origin;
            let hop_headers: Vec<(&str, &str)> = if same_origin {
                headers.to_vec()
            } else {
                headers
                    .iter()
                    .copied()
                    .filter(|(k, _)| {
                        !k.eq_ignore_ascii_case("authorization")
                            && !k.eq_ignore_ascii_case("cookie")
                    })
                    .collect()
            };
            let resp = execute_single(
                &agent,
                cur_method,
                current_url.as_str(),
                cur_body,
                &hop_headers,
                0,
                false,
            )?;
            let status = resp.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let Some(location) = resp.headers().get("location").and_then(|v| v.to_str().ok())
                else {
                    if http_status_as_error {
                        return Err(HttpError::Status {
                            status,
                            message: "redirect without Location header".into(),
                        });
                    }
                    return read_limited_response(resp, max_bytes);
                };
                if hop == max_hops {
                    return Err(HttpError::TooManyRedirects);
                }
                let next = current_url
                    .join(location)
                    .map_err(|e| HttpError::InvalidUrl(e.to_string()))?;
                current_url = validate_url_policy(next.as_str(), url_policy)?;
                if !has_proxy {
                    check_resolved_public_ips(&current_url)?;
                }
                if matches!(status, 301..=303) {
                    cur_method = Method::Get;
                    cur_body = None;
                }
                continue;
            }
            if http_status_as_error && !(200..400).contains(&status) {
                return Err(HttpError::Status {
                    status,
                    message: format!("HTTP {status}"),
                });
            }
            return read_limited_response(resp, max_bytes);
        }
        Err(HttpError::TooManyRedirects)
    }
}

#[derive(Debug, Clone, Copy)]
enum Method {
    Get,
    Post,
}

fn origin_tuple(u: &url::Url) -> (String, Option<String>, Option<u16>) {
    (
        u.scheme().to_owned(),
        u.host_str().map(str::to_owned),
        u.port_or_known_default(),
    )
}

fn execute_single(
    agent: &ureq::Agent,
    method: Method,
    url: &str,
    body: Option<&[u8]>,
    headers: &[(&str, &str)],
    max_redirects: u32,
    http_status_as_error: bool,
) -> Result<ureq::http::Response<ureq::Body>, HttpError> {
    let result = match method {
        Method::Get => {
            let mut req = agent
                .get(url)
                .config()
                .max_redirects(max_redirects)
                .http_status_as_error(http_status_as_error)
                .build();
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            req.call()
        }
        Method::Post => {
            let mut req = agent
                .post(url)
                .config()
                .max_redirects(max_redirects)
                .http_status_as_error(http_status_as_error)
                .build();
            for (k, v) in headers {
                req = req.header(*k, *v);
            }
            req.send(body.unwrap_or(&[]))
        }
    };
    result.map_err(|e| match e {
        ureq::Error::StatusCode(code) => HttpError::Status {
            status: code,
            message: format!("HTTP {code}"),
        },
        other => HttpError::Transport(other.to_string()),
    })
}

fn read_limited_response(
    mut resp: ureq::http::Response<ureq::Body>,
    max_bytes: u64,
) -> Result<HttpResponse, HttpError> {
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_length = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok());
    if let Some(len) = content_length
        && len > max_bytes
    {
        return Err(HttpError::TooLarge(max_bytes));
    }
    use std::io::Read as _;
    let mut reader = resp
        .body_mut()
        .with_config()
        .limit(max_bytes.saturating_add(1))
        .reader();
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|e| map_body_read_error(e, max_bytes))?;
        if n == 0 {
            break;
        }
        if bytes.len() as u64 + n as u64 > max_bytes {
            return Err(HttpError::TooLarge(max_bytes));
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    Ok(HttpResponse {
        status,
        content_type,
        content_length,
        body: bytes,
    })
}

fn map_body_read_error(err: io::Error, max_bytes: u64) -> HttpError {
    let msg = err.to_string();
    if msg.to_ascii_lowercase().contains("too large") || msg.to_ascii_lowercase().contains("limit")
    {
        HttpError::TooLarge(max_bytes)
    } else {
        HttpError::Transport(msg)
    }
}

/// Validate `url` against `policy` synchronously (suitable both pre-flight and inside redirect hops).
pub fn validate_url_policy(url: &str, policy: UrlPolicy) -> Result<url::Url, HttpError> {
    let parsed = url::Url::parse(url).map_err(|e| HttpError::InvalidUrl(e.to_string()))?;
    if policy == UrlPolicy::Any {
        return Ok(parsed);
    }
    if !parsed.scheme().eq_ignore_ascii_case("https") {
        return Err(HttpError::BlockedUrl("only https URLs are allowed".into()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(HttpError::BlockedUrl(
            "URLs with embedded credentials are not allowed".into(),
        ));
    }
    let Some(host) = parsed.host() else {
        return Err(HttpError::InvalidUrl("missing host".into()));
    };
    match host {
        Host::Ipv4(ip) => {
            if !is_public_ipv4(ip) {
                return Err(HttpError::BlockedUrl(format!(
                    "non-public IPv4 host {ip} is blocked"
                )));
            }
        }
        Host::Ipv6(ip) => {
            if !is_public_ipv6(ip) {
                return Err(HttpError::BlockedUrl(format!(
                    "non-public IPv6 host {ip} is blocked"
                )));
            }
        }
        Host::Domain(domain) => {
            let trimmed = domain.trim_end_matches('.');
            let lower = trimmed.to_ascii_lowercase();
            if lower.is_empty()
                || lower == "localhost"
                || lower.ends_with(".localhost")
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
            {
                return Err(HttpError::BlockedUrl(format!(
                    "non-public host {domain} is blocked"
                )));
            }
        }
    }
    Ok(parsed)
}

fn check_resolved_public_ips(parsed: &url::Url) -> Result<(), HttpError> {
    let Some(host) = parsed.host_str() else {
        return Err(HttpError::InvalidUrl("missing host".into()));
    };
    let port = parsed.port_or_known_default().unwrap_or(443);
    if let Ok(addrs) = (host, port).to_socket_addrs() {
        for addr in addrs {
            let public = match addr.ip() {
                IpAddr::V4(v4) => is_public_ipv4(v4),
                IpAddr::V6(v6) => is_public_ipv6(v6),
            };
            if !public {
                return Err(HttpError::BlockedUrl(format!(
                    "resolved non-public address {} is blocked",
                    addr.ip()
                )));
            }
        }
    }
    Ok(())
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    if ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_unspecified()
    {
        return false;
    }
    let b = ip.octets();
    // 0.0.0.0/8 ("this" network)
    if b[0] == 0 {
        return false;
    }
    // 100.64.0.0/10 (Carrier-grade NAT)
    if b[0] == 100 && (64..=127).contains(&b[1]) {
        return false;
    }
    // 192.0.0.0/24, 192.0.2.0/24 (TEST-NET-1), 198.18.0.0/15 (benchmarking),
    // 198.51.100.0/24 (TEST-NET-2), 203.0.113.0/24 (TEST-NET-3), 240.0.0.0/4 (reserved)
    if (b[0] == 192 && b[1] == 0 && (b[2] == 0 || b[2] == 2))
        || (b[0] == 198 && (b[1] == 18 || b[1] == 19))
        || (b[0] == 198 && b[1] == 51 && b[2] == 100)
        || (b[0] == 203 && b[1] == 0 && b[2] == 113)
        || b[0] >= 240
    {
        return false;
    }
    true
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    let seg = ip.segments();
    // Unique local fc00::/7
    if (seg[0] & 0xfe00) == 0xfc00 {
        return false;
    }
    // Link-local fe80::/10
    if (seg[0] & 0xffc0) == 0xfe80 {
        return false;
    }
    true
}

fn resolve_source(source: &ProxySource) -> (Option<String>, Option<ureq::Proxy>) {
    match source {
        ProxySource::Direct => (Some("direct".into()), None),
        ProxySource::Resolve {
            inputs,
            use_system_proxy,
        } => {
            let refs: Vec<&str> = inputs.iter().map(String::as_str).collect();
            resolve_proxy_with_key(&refs, *use_system_proxy)
        }
    }
}

pub(crate) fn build_ureq_agent(
    opts: &HttpClientOptions,
    proxy: Option<ureq::Proxy>,
) -> ureq::Agent {
    let redirects = match opts.default_redirects {
        RedirectPolicy::Follow(n) => n,
        RedirectPolicy::None => 0,
    };
    ureq::Agent::config_builder()
        .timeout_connect(opts.timeout_connect)
        .timeout_recv_response(opts.timeout_recv_response)
        .timeout_recv_body(opts.timeout_recv_body)
        .timeout_global(opts.timeout_global)
        .max_redirects(redirects)
        .http_status_as_error(opts.http_status_as_error)
        .proxy(proxy)
        .user_agent(opts.user_agent.as_str())
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn http_client_sends_user_agent_and_supports_reload_epoch() {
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
        let client = HttpClient::new(HttpClientOptions {
            proxy: ProxySource::Direct,
            timeout_global: Some(Duration::from_secs(3)),
            ..Default::default()
        });
        assert_eq!(client.epoch(), 0);
        // Same proxy configuration does not bump epoch.
        assert!(!client.reload_proxy(ProxySource::Direct));
        assert_eq!(client.epoch(), 0);
        // Changing proxy bumps epoch.
        assert!(client.reload_proxy(ProxySource::Resolve {
            inputs: vec!["http://127.0.0.1:9999".into()],
            use_system_proxy: false,
        }));
        assert_eq!(client.epoch(), 1);
        assert!(client.reload_proxy(ProxySource::Direct));
        assert_eq!(client.epoch(), 2);

        let body = client
            .get_bytes_limited(&url, 1024, &[], RedirectPolicy::None, UrlPolicy::Any)
            .unwrap();
        assert_eq!(body, b"ok");
        let req = server.join().unwrap();
        assert!(
            req.lines()
                .any(|l| l.eq_ignore_ascii_case(&format!("user-agent: {USER_AGENT}"))),
            "{req}"
        );
    }

    #[test]
    fn http_client_enforces_size_limit_and_per_call_redirects() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            // 1) Redirect target check
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut req = [0u8; 512];
                let n = s.read(&mut req).unwrap();
                let req_str = String::from_utf8_lossy(&req[..n]);
                if req_str.starts_with("GET /redir ") {
                    let resp = format!(
                        "HTTP/1.1 302 Found\r\nLocation: http://{addr}/final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    s.write_all(resp.as_bytes()).unwrap();
                } else {
                    s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
                    )
                    .unwrap();
                }
            }
        });
        let client = HttpClient::new(HttpClientOptions {
            proxy: ProxySource::Direct,
            http_status_as_error: false,
            default_redirects: RedirectPolicy::Follow(3),
            timeout_global: Some(Duration::from_secs(3)),
            ..Default::default()
        });

        let no_redir = client
            .get_response_limited(
                &format!("http://{addr}/redir"),
                1024,
                &[],
                RedirectPolicy::None,
                UrlPolicy::Any,
            )
            .unwrap();
        assert_eq!(no_redir.status, 302);

        let too_small = client.get_bytes_limited(
            &format!("http://{addr}/final"),
            4,
            &[],
            RedirectPolicy::None,
            UrlPolicy::Any,
        );
        assert!(matches!(too_small, Err(HttpError::TooLarge(4))));
        server.join().unwrap();
    }

    #[test]
    fn url_policy_blocks_ssrf_targets_and_allows_public_https() {
        for bad in [
            "http://example.com/a",
            "https://user:pass@example.com/a",
            "https://localhost/a",
            "https://sub.localhost/a",
            "https://printer.local/a",
            "https://metadata.internal/a",
            "https://127.0.0.1/a",
            "https://10.0.0.1/a",
            "https://172.16.5.4/a",
            "https://192.168.1.1/a",
            "https://169.254.169.254/latest/meta-data",
            "https://100.64.0.1/a",
            "https://[::1]/a",
            "https://[fe80::1]/a",
            "https://[fd00::1]/a",
            "https://[::ffff:127.0.0.1]/a",
        ] {
            assert!(
                matches!(
                    validate_url_policy(bad, UrlPolicy::PublicHttpsOnly),
                    Err(HttpError::BlockedUrl(_))
                ),
                "expected BlockedUrl for {bad}"
            );
        }

        assert!(
            validate_url_policy(
                "https://93.184.216.34/asset.png",
                UrlPolicy::PublicHttpsOnly
            )
            .is_ok()
        );
        assert!(
            validate_url_policy(
                "https://cdn.example.com/cover.jpg",
                UrlPolicy::PublicHttpsOnly
            )
            .is_ok()
        );
    }
}
