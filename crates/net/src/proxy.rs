//! Proxy/mirror input classification and Windows system proxy detection.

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

/// Resolve the first valid proxy/mirror from `inputs`, falling back to
/// environment variables (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`) and then
/// Windows system proxy settings.
pub fn resolve_network_proxy(inputs: &[&str]) -> NetworkProxy {
    for raw in inputs {
        if let Some(input) = classify_proxy_or_mirror(raw) {
            match input {
                ProxyInput::MirrorPrefix(prefix) => {
                    return NetworkProxy {
                        transport_proxy: None,
                        custom_mirror_prefix: Some(prefix),
                    };
                }
                ProxyInput::Transport(url) => {
                    if let Ok(proxy) = ureq::Proxy::new(&url) {
                        return NetworkProxy {
                            transport_proxy: Some(proxy),
                            custom_mirror_prefix: None,
                        };
                    }
                }
            }
        }
    }

    if let Some(env_proxy) = ureq::Proxy::try_from_env() {
        return NetworkProxy {
            transport_proxy: Some(env_proxy),
            custom_mirror_prefix: None,
        };
    }

    if let Some(sys_url) = detect_windows_system_proxy()
        && let Ok(proxy) = ureq::Proxy::new(&sys_url)
    {
        return NetworkProxy {
            transport_proxy: Some(proxy),
            custom_mirror_prefix: None,
        };
    }

    NetworkProxy::default()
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
}
