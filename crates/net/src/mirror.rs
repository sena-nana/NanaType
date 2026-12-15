//! Shared GitHub mirror list and SHA-256-verified file downloader.

use std::fmt::Write;
use std::io::{Read, Write as IoWrite};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

/// Public GitHub file proxies, in fallback order. They take the full
/// `https://github.com/...` URL after their own address. None of them is
/// trusted: what they return is verified by exact size and SHA-256.
pub const BUILTIN_PROXIES: &[&str] = &[
    "https://gh-proxy.com/",
    "https://ghfast.top/",
    "https://ghproxy.net/",
];

/// Public GitHub file proxies with short labels, in fallback order.
pub const BUILTIN_GITHUB_MIRRORS: &[(&str, &str)] = &[
    ("gh-proxy.com", BUILTIN_PROXIES[0]),
    ("ghfast.top", BUILTIN_PROXIES[1]),
    ("ghproxy.net", BUILTIN_PROXIES[2]),
];

const CHUNK: usize = 64 * 1024;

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

/// Lowercase hex encoding.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Decode `N` bytes of hex (case-insensitive).
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let bytes = text.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for i in 0..N {
        let hi = nibble(bytes[i * 2])?;
        let lo = nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Compute the byte length and lowercase SHA-256 hex digest of a file by streaming.
pub fn sha256_file(path: &Path) -> std::io::Result<(u64, String)> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok((total, hex(&hasher.finalize())))
}

/// Return `true` when `path` is a regular file matching `expected_sha256`
/// (case-insensitive) and, when specified, `expected_size`.
pub fn verify_file_sha256(path: &Path, expected_sha256: &str, expected_size: Option<u64>) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || expected_size.is_some_and(|s| meta.len() != s) {
        return false;
    }
    let Ok((len, actual)) = sha256_file(path) else {
        return false;
    };
    expected_size.is_none_or(|s| len == s) && actual.eq_ignore_ascii_case(expected_sha256)
}

/// Failure from [`fetch_to_verified`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    Cancelled,
    Io(String),
    Message(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("download cancelled"),
            Self::Io(e) | Self::Message(e) => f.write_str(e),
        }
    }
}

/// Stream `url` into `partial` while verifying exact `expected_size` and lowercase `expected_sha256`.
pub fn fetch_to_verified(
    agent: &ureq::Agent,
    url: &str,
    partial: &Path,
    expected_size: u64,
    expected_sha256: &str,
    cancel: Option<&AtomicBool>,
    mut progress: impl FnMut(u64),
) -> Result<(), FetchError> {
    let response = agent
        .get(url)
        .call()
        .map_err(|e| FetchError::Message(e.to_string()))?;
    // One byte over the size, so an oversized body is seen, not truncated.
    let mut body = response
        .into_body()
        .into_with_config()
        .limit(expected_size + 1)
        .reader();
    let mut file = std::fs::File::create(partial).map_err(|e| FetchError::Io(e.to_string()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    let (mut done, mut reported) = (0u64, 0u64);
    let step = (expected_size / 100).max(CHUNK as u64);
    progress(0);
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(FetchError::Cancelled);
        }
        let n = body
            .read(&mut buf)
            .map_err(|e| FetchError::Message(e.to_string()))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > expected_size {
            return Err(FetchError::Message("larger than published".into()));
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])
            .map_err(|e| FetchError::Io(e.to_string()))?;
        if done - reported >= step || done == expected_size {
            reported = done;
            progress(done);
        }
    }
    file.sync_all().map_err(|e| FetchError::Io(e.to_string()))?;
    if done != expected_size {
        return Err(FetchError::Message("shorter than published".into()));
    }
    if !hex(&hasher.finalize()).eq_ignore_ascii_case(expected_sha256) {
        return Err(FetchError::Message("checksum mismatch".into()));
    }
    Ok(())
}

/// Download a pinned GitHub release asset into `dest`, trying `custom_proxy`
/// (if valid mirror prefix), direct `github_url`, then [`BUILTIN_GITHUB_MIRRORS`].
/// Reuses an existing copy at `dest` when its size and SHA-256 already match.
pub fn download_github_pinned(
    dest: &Path,
    github_url: &str,
    custom_proxy: &str,
    expected_size: u64,
    expected_sha256: &str,
    timeout: Duration,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if verify_file_sha256(dest, expected_sha256, Some(expected_size)) {
        return Ok(dest.to_path_buf());
    }

    let mut sources: Vec<(&str, String)> = Vec::new();
    let custom = normalize_mirror_prefix(custom_proxy);
    if let Some(ref prefix) = custom {
        sources.push((prefix.as_str(), format!("{prefix}{github_url}")));
    }
    sources.push(("GitHub", github_url.to_owned()));
    for &(label, prefix) in BUILTIN_GITHUB_MIRRORS {
        sources.push((label, format!("{prefix}{github_url}")));
    }

    let file_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "asset".to_owned());
    let partial = dest.with_file_name(format!("{file_name}.part"));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .user_agent(concat!("NanaType/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();

    let mut failures = Vec::new();
    for (label, url) in sources {
        match fetch_to_verified(
            &agent,
            &url,
            &partial,
            expected_size,
            expected_sha256,
            None,
            |done| on_progress(done, expected_size),
        ) {
            Ok(()) => {
                std::fs::rename(&partial, dest).map_err(|e| e.to_string())?;
                return Ok(dest.to_path_buf());
            }
            Err(e) => {
                let _ = std::fs::remove_file(&partial);
                failures.push(format!("{label}: {e}"));
            }
        }
    }
    Err(failures.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn normalize_mirror_prefix_accepts_https_and_loopback() {
        assert_eq!(
            normalize_mirror_prefix("https://gh-proxy.com"),
            Some("https://gh-proxy.com/".into())
        );
        assert_eq!(
            normalize_mirror_prefix("http://127.0.0.1:8080"),
            Some("http://127.0.0.1:8080/".into())
        );
        assert_eq!(normalize_mirror_prefix("http://example.com"), None);
        assert_eq!(normalize_mirror_prefix("https://a.com?x=1"), None);
    }

    #[test]
    fn verify_file_sha256_validates_and_rejects_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.bin");
        let payload = b"hello nanatype";
        std::fs::write(&path, payload).unwrap();
        let digest = hex(&Sha256::digest(payload));
        assert!(verify_file_sha256(
            &path,
            &digest,
            Some(payload.len() as u64)
        ));
        assert!(!verify_file_sha256(&path, &digest, Some(999)));
        assert!(!verify_file_sha256(
            &path,
            &"0".repeat(64),
            Some(payload.len() as u64)
        ));
    }

    #[test]
    fn fetch_to_verified_streams_and_verifies_digest() {
        let payload = b"verified release bytes";
        let expected_hash = hex(&Sha256::digest(payload));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/asset", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 1024]);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            )
            .unwrap();
            stream.write_all(payload).unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("asset.part");
        let agent: ureq::Agent = ureq::Agent::new_with_defaults();
        let mut last = 0;
        fetch_to_verified(
            &agent,
            &url,
            &partial,
            payload.len() as u64,
            &expected_hash,
            None,
            |done| last = done,
        )
        .unwrap();
        assert_eq!(last, payload.len() as u64);
        assert_eq!(std::fs::read(&partial).unwrap(), payload);
        server.join().unwrap();
    }
}
