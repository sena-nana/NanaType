//! Proxy/mirror input classification and OS system proxy detection.

/// Classified user-entered proxy or mirror prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyInput {
    Transport(String),
    MirrorPrefix(String),
}

/// Resolved proxy/mirror configuration ready to pass into `ureq` agents or mirror builders.
#[derive(Debug, Clone, Default)]
pub struct NetworkProxy {
    pub transport_proxy: Option<ureq::Proxy>,
    pub custom_mirror_prefix: Option<String>,
}

/// Resolve user proxy/mirror settings from `inputs`, collecting both the first
/// valid GitHub mirror prefix and the first valid transport proxy without
/// returning early. If no explicit transport proxy is found in `inputs`, falls
/// back to environment variables (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`) and
/// then OS system proxy settings (Windows registry / macOS `scutil --proxy`).
pub fn resolve_network_proxy(inputs: &[&str]) -> NetworkProxy {
    resolve_network_proxy_with(inputs, ureq::Proxy::try_from_env, || {
        detect_system_proxy().and_then(|sys_url| ureq::Proxy::new(&sys_url).ok())
    })
}

/// Resolve both the canonical proxy key (for agent hot-reloading) and the
/// parsed transport proxy from explicit `inputs`, environment variables, and
/// optionally OS system proxy settings.
pub(crate) fn resolve_proxy_with_key(
    inputs: &[&str],
    use_system_proxy: bool,
) -> (Option<String>, Option<ureq::Proxy>) {
    for raw in inputs {
        if let Some(ProxyInput::Transport(url)) = classify_proxy_or_mirror(raw)
            && let Ok(proxy) = ureq::Proxy::new(&url)
        {
            return (Some(format!("explicit:{url}")), Some(proxy));
        }
    }
    if let Some(env_proxy) = ureq::Proxy::try_from_env() {
        return (Some(format!("env:{env_proxy:?}")), Some(env_proxy));
    }
    if use_system_proxy
        && let Some(sys_url) = detect_system_proxy()
        && let Ok(proxy) = ureq::Proxy::new(&sys_url)
    {
        return (Some(format!("system:{sys_url}")), Some(proxy));
    }
    (None, None)
}

/// Returns `true` when `raw` parses as a supported `ureq` transport proxy URL.
pub fn is_valid_transport_proxy(raw: &str) -> bool {
    ureq::Proxy::new(raw).is_ok()
}

fn resolve_network_proxy_with(
    inputs: &[&str],
    env_proxy: impl FnOnce() -> Option<ureq::Proxy>,
    system_proxy: impl FnOnce() -> Option<ureq::Proxy>,
) -> NetworkProxy {
    let mut custom_mirror_prefix = None;
    let mut transport_proxy = None;

    for raw in inputs {
        if let Some(input) = classify_proxy_or_mirror(raw) {
            match input {
                ProxyInput::MirrorPrefix(prefix) => {
                    if custom_mirror_prefix.is_none() {
                        custom_mirror_prefix = Some(prefix);
                    }
                }
                ProxyInput::Transport(url) => {
                    if transport_proxy.is_none()
                        && let Ok(proxy) = ureq::Proxy::new(&url)
                    {
                        transport_proxy = Some(proxy);
                    }
                }
            }
        }
    }

    if transport_proxy.is_none() {
        transport_proxy = env_proxy().or_else(system_proxy);
    }

    NetworkProxy {
        transport_proxy,
        custom_mirror_prefix,
    }
}

/// Validate and normalize a user-supplied GitHub mirror prefix (`https://...`
/// or loopback `http://...`), ensuring a trailing `/`.
pub fn normalize_mirror_prefix(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://").filter(|r| loopback(r)))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.is_empty() || text.contains(char::is_whitespace) || text.contains(['?', '#']) {
        return None;
    }
    let mut prefix = text.to_owned();
    if !prefix.ends_with('/') {
        prefix.push('/');
    }
    Some(prefix)
}

fn loopback(rest: &str) -> bool {
    ["127.0.0.1", "localhost", "[::1]"].iter().any(|host| {
        rest.strip_prefix(host)
            .is_some_and(|r| r.is_empty() || r.starts_with([':', '/']))
    })
}

/// Validate an optional SOCKS5 proxy URL (`socks5://host:port` or
/// `socks5://user:password@host:port`). Empty input returns `Ok(None)`.
pub fn validate_socks5_proxy(value: &str) -> Result<Option<String>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let url = url::Url::parse(value).map_err(|_| "Invalid SOCKS5 proxy URL")?;
    if url.scheme() != "socks5"
        || url.host_str().is_none()
        || url.port().is_none()
        || !matches!(url.path(), "" | "/")
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use socks5://host:port or socks5://user:password@host:port".into());
    }
    Ok(Some(value.into()))
}

/// Classify a user proxy/mirror string as either a transport proxy URL
/// (`socks5://`, `http://`, `host:port`, `https://host:port`) or a GitHub
/// HTTPS mirror prefix (`https://gh-proxy.com/`).
pub fn classify_proxy_or_mirror(raw: &str) -> Option<ProxyInput> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("socks5://")
        || lower.starts_with("socks5h://")
        || lower.starts_with("socks4://")
        || lower.starts_with("socks4a://")
        || lower.starts_with("socks://")
        || lower.starts_with("http://")
    {
        return Some(ProxyInput::Transport(trimmed.to_owned()));
    }
    if lower.starts_with("https://") {
        let rest = &trimmed[8..];
        let authority = rest.split('/').next().unwrap_or("");
        let has_port = authority
            .rsplit_once(':')
            .is_some_and(|(_, p)| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
        if !trimmed.ends_with('/') && (authority.contains('@') || has_port) {
            return Some(ProxyInput::Transport(trimmed.to_owned()));
        }
        return normalize_mirror_prefix(trimmed).map(ProxyInput::MirrorPrefix);
    }
    if !trimmed.contains("://") {
        return Some(ProxyInput::Transport(format!("http://{trimmed}")));
    }
    None
}

/// Parse Windows `Internet Settings\ProxyServer` registry value (`host:port`
/// or `http=...;https=...;socks=...`).
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return match classify_proxy_or_mirror(trimmed)? {
            ProxyInput::Transport(url) => Some(url),
            ProxyInput::MirrorPrefix(_) => None,
        };
    }
    let mut http = None;
    let mut https = None;
    let mut socks = None;
    for part in trimmed.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        match k.trim().to_ascii_lowercase().as_str() {
            "https" => https = Some(val),
            "http" => http = Some(val),
            "socks" => socks = Some(val),
            _ => {}
        }
    }
    if let Some(addr) = https.or(http) {
        if addr.contains("://") {
            Some(addr.to_owned())
        } else {
            Some(format!("http://{addr}"))
        }
    } else if let Some(addr) = socks {
        if addr.contains("://") {
            Some(addr.to_owned())
        } else {
            Some(format!("socks5://{addr}"))
        }
    } else {
        None
    }
}

/// Read the active Windows system proxy from `HKCU\...\Internet Settings`
/// when `ProxyEnable != 0`. Returns `None` on non-Windows platforms.
#[cfg(windows)]
pub fn detect_windows_system_proxy() -> Option<String> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::PCWSTR;

    fn utf16_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    let subkey = utf16_z("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let enable_name = utf16_z("ProxyEnable");
    let mut enabled: u32 = 0;
    let mut enabled_len = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(enable_name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut enabled).cast()),
            Some(&raw mut enabled_len),
        )
    };
    if rc != ERROR_SUCCESS || enabled == 0 {
        return None;
    }

    let server_name = utf16_z("ProxyServer");
    let mut byte_len: u32 = 0;
    let rc_size = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(server_name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&raw mut byte_len),
        )
    };
    if rc_size != ERROR_SUCCESS || byte_len == 0 || byte_len > 4096 {
        return None;
    }
    let word_len = (byte_len as usize).div_ceil(2);
    let mut buf = vec![0u16; word_len];
    let rc_val = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(server_name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut byte_len),
        )
    };
    if rc_val != ERROR_SUCCESS {
        return None;
    }
    let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let server = String::from_utf16_lossy(&buf[..nul]);
    parse_windows_proxy_server(&server)
}

#[cfg(not(windows))]
pub fn detect_windows_system_proxy() -> Option<String> {
    None
}

fn format_macos_proxy(scheme: &str, host: Option<&str>, port: Option<u16>) -> Option<String> {
    let host = host?.trim();
    if host.is_empty() {
        return None;
    }
    if host.contains("://") {
        return Some(host.to_owned());
    }
    let port = port?;
    if host.contains(':') && !host.starts_with('[') {
        Some(format!("{scheme}://[{host}]:{port}"))
    } else {
        Some(format!("{scheme}://{host}:{port}"))
    }
}

/// Parse `scutil --proxy` dictionary output into a proxy URL (`http://...` or
/// `socks5://...`), preferring HTTPS, then HTTP, then SOCKS.
pub fn parse_macos_scutil_proxy(raw: &str) -> Option<String> {
    let mut depth = 0usize;
    let mut https_enable = false;
    let mut https_proxy = None;
    let mut https_port = None;
    let mut http_enable = false;
    let mut http_proxy = None;
    let mut http_port = None;
    let mut socks_enable = false;
    let mut socks_proxy = None;
    let mut socks_port = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "}" {
            depth = depth.saturating_sub(1);
            continue;
        }
        if trimmed.ends_with('{') {
            depth += 1;
            continue;
        }
        if depth != 1 {
            continue;
        }
        let Some((key, val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        let non_empty = (!val.is_empty()).then_some(val);
        let port = val.parse::<u16>().ok().filter(|&p| p > 0);
        match key {
            "HTTPSEnable" => https_enable = val == "1",
            "HTTPSProxy" => https_proxy = non_empty,
            "HTTPSPort" => https_port = port,
            "HTTPEnable" => http_enable = val == "1",
            "HTTPProxy" => http_proxy = non_empty,
            "HTTPPort" => http_port = port,
            "SOCKSEnable" => socks_enable = val == "1",
            "SOCKSProxy" => socks_proxy = non_empty,
            "SOCKSPort" => socks_port = port,
            _ => {}
        }
    }

    if https_enable && let Some(url) = format_macos_proxy("http", https_proxy, https_port) {
        return Some(url);
    }
    if http_enable && let Some(url) = format_macos_proxy("http", http_proxy, http_port) {
        return Some(url);
    }
    if socks_enable && let Some(url) = format_macos_proxy("socks5", socks_proxy, socks_port) {
        return Some(url);
    }
    None
}

/// Read the active macOS system proxy from `scutil --proxy`.
/// Returns `None` on non-macOS platforms.
#[cfg(target_os = "macos")]
pub fn detect_macos_system_proxy() -> Option<String> {
    let output = std::process::Command::new("scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_macos_scutil_proxy(&stdout)
}

#[cfg(not(target_os = "macos"))]
pub fn detect_macos_system_proxy() -> Option<String> {
    None
}

fn detect_system_proxy() -> Option<String> {
    detect_windows_system_proxy().or_else(detect_macos_system_proxy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_proxies_mirrors_and_windows_proxy_strings() {
        assert_eq!(
            classify_proxy_or_mirror("socks5://127.0.0.1:7890"),
            Some(ProxyInput::Transport("socks5://127.0.0.1:7890".into()))
        );
        assert_eq!(
            classify_proxy_or_mirror("http://user:pw@127.0.0.1:8080"),
            Some(ProxyInput::Transport(
                "http://user:pw@127.0.0.1:8080".into()
            ))
        );
        assert_eq!(
            classify_proxy_or_mirror("127.0.0.1:7890"),
            Some(ProxyInput::Transport("http://127.0.0.1:7890".into()))
        );
        assert_eq!(
            classify_proxy_or_mirror("https://gh-proxy.com/"),
            Some(ProxyInput::MirrorPrefix("https://gh-proxy.com/".into()))
        );
        assert_eq!(
            classify_proxy_or_mirror("https://ghfast.top"),
            Some(ProxyInput::MirrorPrefix("https://ghfast.top/".into()))
        );
        assert_eq!(
            classify_proxy_or_mirror("https://127.0.0.1:8443"),
            Some(ProxyInput::Transport("https://127.0.0.1:8443".into()))
        );

        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891").as_deref(),
            Some("http://127.0.0.1:7891")
        );
        assert_eq!(
            parse_windows_proxy_server("socks=127.0.0.1:1080").as_deref(),
            Some("socks5://127.0.0.1:1080")
        );
        assert_eq!(validate_socks5_proxy("   ").unwrap(), None);
        assert_eq!(
            validate_socks5_proxy("socks5://user:pw@127.0.0.1:1080").unwrap(),
            Some("socks5://user:pw@127.0.0.1:1080".into())
        );
        assert!(validate_socks5_proxy("http://127.0.0.1:8080").is_err());
        assert!(validate_socks5_proxy("socks5://127.0.0.1:1080/path").is_err());
    }

    #[test]
    fn resolve_network_proxy_collects_mirror_and_fallback_transport_together() {
        // Mirror first, explicit fallback transport second.
        let net = resolve_network_proxy_with(
            &["https://gh-proxy.com", "socks5://127.0.0.1:7890"],
            || None,
            || None,
        );
        assert_eq!(
            net.custom_mirror_prefix.as_deref(),
            Some("https://gh-proxy.com/")
        );
        assert!(net.transport_proxy.is_some());

        // Transport first, mirror second.
        let net = resolve_network_proxy_with(
            &["http://127.0.0.1:8080", "https://ghfast.top/"],
            || None,
            || None,
        );
        assert_eq!(
            net.custom_mirror_prefix.as_deref(),
            Some("https://ghfast.top/")
        );
        assert!(net.transport_proxy.is_some());

        // Mirror with no explicit transport falls back to env proxy while keeping mirror.
        let net = resolve_network_proxy_with(
            &["https://gh-proxy.com/"],
            || ureq::Proxy::new("http://127.0.0.1:8888").ok(),
            || None,
        );
        assert_eq!(
            net.custom_mirror_prefix.as_deref(),
            Some("https://gh-proxy.com/")
        );
        assert!(net.transport_proxy.is_some());

        // Mirror with no explicit/env transport falls back to OS system proxy while keeping mirror.
        let net = resolve_network_proxy_with(
            &["https://gh-proxy.com/"],
            || None,
            || ureq::Proxy::new("socks5://127.0.0.1:1080").ok(),
        );
        assert_eq!(
            net.custom_mirror_prefix.as_deref(),
            Some("https://gh-proxy.com/")
        );
        assert!(net.transport_proxy.is_some());

        // Public resolve_network_proxy collects mirror + explicit fallback together.
        let net = resolve_network_proxy(&["https://gh-proxy.com/", "http://127.0.0.1:7890"]);
        assert_eq!(
            net.custom_mirror_prefix.as_deref(),
            Some("https://gh-proxy.com/")
        );
        assert!(net.transport_proxy.is_some());
    }

    #[test]
    fn parses_macos_scutil_proxy_output() {
        let https_and_http = "\
<dictionary> {
  ExceptionsList : <array> {
    0 : *.local
    1 : 169.254/16
  }
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7891
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 1
  SOCKSPort : 7892
  SOCKSProxy : 127.0.0.1
}
";
        assert_eq!(
            parse_macos_scutil_proxy(https_and_http).as_deref(),
            Some("http://127.0.0.1:7891")
        );

        let socks_only = "\
<dictionary> {
  HTTPEnable : 0
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 0
  SOCKSEnable : 1
  SOCKSPort : 1080
  SOCKSProxy : ::1
}
";
        assert_eq!(
            parse_macos_scutil_proxy(socks_only).as_deref(),
            Some("socks5://[::1]:1080")
        );

        let disabled = "\
<dictionary> {
  HTTPEnable : 0
  HTTPSEnable : 0
  SOCKSEnable : 0
}
";
        assert_eq!(parse_macos_scutil_proxy(disabled), None);
    }
}
