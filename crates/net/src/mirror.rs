//! Shared GitHub mirror list and SHA-256-verified file downloader.

use std::fmt::Write;
use std::fs::OpenOptions;
use std::io::{Read, Write as IoWrite};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::http::{HttpOptions, ProxyMode, build_agent};
use crate::proxy::NetworkProxy;
pub use crate::proxy::normalize_mirror_prefix;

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
    let proxy_inputs = [custom_proxy];
    let agent = build_agent(&HttpOptions {
        proxy: ProxyMode::Resolve(&proxy_inputs),
        timeout_global: Some(timeout),
        ..Default::default()
    });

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
                nanatype_model::rename_atomic_part(&partial, dest).map_err(|e| e.to_string())?;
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

/// Candidate download source for [`probe_and_download`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadCandidate {
    pub label: String,
    pub url: String,
    pub via_proxy: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeDownloadStage {
    Probing,
    Downloading,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeDownloadProgress<'a> {
    pub stage: ProbeDownloadStage,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub bytes_per_sec: u64,
    pub source_label: &'a str,
}

/// Parameters controlling [`probe_and_download`].
#[derive(Debug, Clone)]
pub struct ProbeDownloadOptions<'a> {
    pub proxy: &'a NetworkProxy,
    pub partial_path: &'a Path,
    pub estimated_bytes: u64,
    pub expected_size: Option<u64>,
    pub expected_sha256: Option<&'a str>,
    pub max_bytes: u64,
    pub probe_fastest: bool,
    pub probe_timeout: Duration,
    pub connect_timeout: Duration,
    pub recv_timeout: Duration,
}

enum ResumableError {
    Cancelled,
    CorruptRange,
    PartialProgress,
    Transient(String),
}

/// Probe candidate mirrors concurrently using `Range: bytes=0-0` (rejecting
/// HTML error pages and supporting non-stalling cancellation), then download
/// into `opts.partial_path` with HTTP `Range` resumption and streaming SHA-256
/// verification.
pub fn probe_and_download(
    candidates: Vec<DownloadCandidate>,
    opts: &ProbeDownloadOptions<'_>,
    cancel: Option<&Arc<AtomicBool>>,
    mut on_progress: impl FnMut(ProbeDownloadProgress<'_>),
) -> Result<(), FetchError> {
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(FetchError::Cancelled);
    }

    let ordered = if opts.probe_fastest && candidates.len() > 1 {
        probe_candidates(candidates, opts, cancel, &mut on_progress)?
    } else {
        candidates
    };

    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(FetchError::Cancelled);
    }

    let direct_agent = build_agent(&HttpOptions {
        proxy: ProxyMode::Explicit(None),
        timeout_connect: Some(opts.connect_timeout),
        timeout_recv_response: Some(opts.recv_timeout),
        timeout_recv_body: Some(opts.recv_timeout),
        http_status_as_error: false,
        ..Default::default()
    });
    let proxy_agent = opts.proxy.transport_proxy.as_ref().map(|p| {
        build_agent(&HttpOptions {
            proxy: ProxyMode::Explicit(Some(p.clone())),
            timeout_connect: Some(opts.connect_timeout),
            timeout_recv_response: Some(opts.recv_timeout),
            timeout_recv_body: Some(opts.recv_timeout),
            http_status_as_error: false,
            ..Default::default()
        })
    });

    let mut errors = Vec::new();
    for cand in ordered {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(FetchError::Cancelled);
        }
        let agent = if cand.via_proxy {
            proxy_agent.as_ref().unwrap_or(&direct_agent)
        } else {
            &direct_agent
        };

        // Allow one clean restart if a stale `.part` triggers HTTP 416, and allow
        // bounded-slice `Range` resumption while a slow mirror keeps making progress.
        let mut restart_budget = 1u8;
        loop {
            match download_one_resumable(agent, &cand, opts, cancel, &mut on_progress) {
                Ok(()) => return Ok(()),
                Err(ResumableError::Cancelled) => return Err(FetchError::Cancelled),
                Err(ResumableError::CorruptRange) if restart_budget > 0 => {
                    restart_budget -= 1;
                    let _ = std::fs::remove_file(opts.partial_path);
                }
                Err(ResumableError::CorruptRange) => {
                    let _ = std::fs::remove_file(opts.partial_path);
                    errors.push(format!("{}: HTTP 416", cand.label));
                    break;
                }
                Err(ResumableError::PartialProgress) => {}
                Err(ResumableError::Transient(msg)) => {
                    errors.push(format!("{}: {msg}", cand.label));
                    break;
                }
            }
        }
    }

    Err(FetchError::Message(errors.join("; ")))
}

fn probe_candidates(
    candidates: Vec<DownloadCandidate>,
    opts: &ProbeDownloadOptions<'_>,
    cancel: Option<&Arc<AtomicBool>>,
    on_progress: &mut impl FnMut(ProbeDownloadProgress<'_>),
) -> Result<Vec<DownloadCandidate>, FetchError> {
    on_progress(ProbeDownloadProgress {
        stage: ProbeDownloadStage::Probing,
        downloaded_bytes: 0,
        total_bytes: opts.estimated_bytes,
        bytes_per_sec: 0,
        source_label: "",
    });

    let direct_probe = build_agent(&HttpOptions {
        proxy: ProxyMode::Explicit(None),
        timeout_global: Some(opts.probe_timeout),
        timeout_connect: Some(opts.probe_timeout),
        timeout_recv_response: Some(opts.probe_timeout),
        http_status_as_error: false,
        ..Default::default()
    });
    let proxy_probe = opts.proxy.transport_proxy.as_ref().map(|p| {
        build_agent(&HttpOptions {
            proxy: ProxyMode::Explicit(Some(p.clone())),
            timeout_global: Some(opts.probe_timeout),
            timeout_connect: Some(opts.probe_timeout),
            timeout_recv_response: Some(opts.probe_timeout),
            http_status_as_error: false,
            ..Default::default()
        })
    });

    let count = candidates.len();
    let (tx, rx) = mpsc::channel::<(usize, Duration)>();
    let mut handles = Vec::with_capacity(count);
    for (idx, cand) in candidates.iter().enumerate() {
        let tx = tx.clone();
        let agent = if cand.via_proxy {
            proxy_probe.as_ref().unwrap_or(&direct_probe).clone()
        } else {
            direct_probe.clone()
        };
        let url = cand.url.clone();
        let cancel_flag = cancel.cloned();
        if let Ok(handle) = std::thread::Builder::new()
            .name(format!("nanatype-net-probe-{idx}"))
            .spawn(move || {
                if cancel_flag.as_ref().is_some_and(|c| c.load(Ordering::Acquire)) {
                    return;
                }
                let started = Instant::now();
                if let Ok(resp) = agent.get(&url).header("Range", "bytes=0-0").call() {
                    let code = resp.status().as_u16();
                    if (code == 200 || code == 206) && !is_html_content_type(&resp) {
                        let mut sample = [0u8; 64];
                        let mut r = resp.into_body().into_reader();
                        if let Ok(n) = r.read(&mut sample)
                            && n > 0
                            && !looks_like_html(&sample[..n])
                        {
                            let _ = tx.send((idx, started.elapsed()));
                        }
                    }
                }
            })
        {
            handles.push(handle);
        }
    }
    drop(tx);

    let deadline = Instant::now() + opts.probe_timeout;
    let mut ranked = Vec::new();
    while ranked.len() < count {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(FetchError::Cancelled);
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let step = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(80));
        match rx.recv_timeout(step) {
            Ok((idx, elapsed)) => ranked.push((idx, elapsed)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    for handle in handles {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(FetchError::Cancelled);
        }
        let _ = handle.join();
    }

    ranked.sort_by_key(|&(_, elapsed)| elapsed);
    let mut ordered = Vec::with_capacity(count);
    let mut seen = vec![false; count];
    for (idx, _) in ranked {
        if !seen[idx] {
            seen[idx] = true;
            ordered.push(candidates[idx].clone());
        }
    }
    for (idx, cand) in candidates.into_iter().enumerate() {
        if !seen[idx] {
            ordered.push(cand);
        }
    }
    Ok(ordered)
}

fn download_one_resumable(
    agent: &ureq::Agent,
    cand: &DownloadCandidate,
    opts: &ProbeDownloadOptions<'_>,
    cancel: Option<&Arc<AtomicBool>>,
    on_progress: &mut impl FnMut(ProbeDownloadProgress<'_>),
) -> Result<(), ResumableError> {
    if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
        return Err(ResumableError::Cancelled);
    }
    let existing_len = std::fs::metadata(opts.partial_path).map_or(0, |m| m.len());
    let mut req = agent.get(&cand.url);
    if existing_len > 0 {
        req = req.header("Range", format!("bytes={existing_len}-"));
    }
    let response = req.call().map_err(|e| {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            ResumableError::Cancelled
        } else {
            ResumableError::Transient(e.to_string())
        }
    })?;

    let status = response.status().as_u16();
    if status == 416 {
        return Err(ResumableError::CorruptRange);
    }
    if status != 200 && status != 206 {
        return Err(ResumableError::Transient(format!("HTTP {status}")));
    }
    if is_html_content_type(&response) {
        return Err(ResumableError::Transient(
            "unexpected HTML response".into(),
        ));
    }

    let accept_ranges_bytes = response
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("bytes"));
    let content_length = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&n| n > 0);
    let content_range = response
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_range);

    let (mut downloaded_bytes, total_bytes, expected_total, mut file, mut hasher) =
        if status == 206 && existing_len > 0 {
            let Some((start, total_opt)) = content_range else {
                return Err(ResumableError::Transient(
                    "missing or invalid Content-Range on 206".into(),
                ));
            };
            if start != existing_len {
                return Err(ResumableError::CorruptRange);
            }
            let exact =
                total_opt.or_else(|| content_length.map(|cl| existing_len.saturating_add(cl)));
            let total = exact.or(opts.expected_size).unwrap_or(opts.estimated_bytes);
            let mut hasher = Sha256::new();
            if opts.expected_sha256.is_some() {
                hash_prefix(opts.partial_path, existing_len, &mut hasher, cancel)?;
            }
            let file = OpenOptions::new()
                .append(true)
                .open(opts.partial_path)
                .map_err(|e| ResumableError::Transient(e.to_string()))?;
            (existing_len, total, exact, file, hasher)
        } else {
            let total = content_length
                .or(opts.expected_size)
                .unwrap_or(opts.estimated_bytes);
            let file = std::fs::File::create(opts.partial_path)
                .map_err(|e| ResumableError::Transient(e.to_string()))?;
            (0u64, total, content_length, file, Sha256::new())
        };

    let limit = opts
        .expected_size
        .map_or(opts.max_bytes, |s| s.min(opts.max_bytes))
        .saturating_add(1);
    let mut reader = response
        .into_body()
        .into_with_config()
        .limit(limit)
        .reader();
    let mut buf = vec![0u8; CHUNK];
    let started_at = Instant::now();
    let initial_bytes = downloaded_bytes;
    let mut last_report = Instant::now() - Duration::from_secs(1);

    let report_progress = |downloaded: u64, cb: &mut dyn FnMut(ProbeDownloadProgress<'_>)| {
        let secs = started_at.elapsed().as_secs_f64().max(0.05);
        let bytes_per_sec = ((downloaded.saturating_sub(initial_bytes)) as f64 / secs)
            .round()
            .max(0.0) as u64;
        cb(ProbeDownloadProgress {
            stage: ProbeDownloadStage::Downloading,
            downloaded_bytes: downloaded,
            total_bytes: total_bytes.max(downloaded),
            bytes_per_sec,
            source_label: &cand.label,
        });
    };

    let resumable = status == 206 || (existing_len == 0 && accept_ranges_bytes);
    let mut bytes_written_this_call = 0u64;
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(ResumableError::Cancelled);
        }
        let n = reader.read(&mut buf).map_err(|e| {
            if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
                ResumableError::Cancelled
            } else if resumable && bytes_written_this_call > 0 {
                let _ = file.flush();
                ResumableError::PartialProgress
            } else {
                ResumableError::Transient(e.to_string())
            }
        })?;
        if n == 0 {
            break;
        }
        if downloaded_bytes == 0 && looks_like_html(&buf[..n]) {
            drop(file);
            let _ = std::fs::remove_file(opts.partial_path);
            return Err(ResumableError::Transient("unexpected HTML payload".into()));
        }
        downloaded_bytes = downloaded_bytes.saturating_add(n as u64);
        bytes_written_this_call = bytes_written_this_call.saturating_add(n as u64);
        if downloaded_bytes > opts.max_bytes
            || opts.expected_size.is_some_and(|exp| downloaded_bytes > exp)
        {
            drop(file);
            let _ = std::fs::remove_file(opts.partial_path);
            return Err(ResumableError::Transient("larger than published".into()));
        }
        if opts.expected_sha256.is_some() {
            hasher.update(&buf[..n]);
        }
        file.write_all(&buf[..n])
            .map_err(|e| ResumableError::Transient(e.to_string()))?;
        if last_report.elapsed() >= Duration::from_millis(150) {
            report_progress(downloaded_bytes, on_progress);
            last_report = Instant::now();
        }
    }

    file.sync_all()
        .map_err(|e| ResumableError::Transient(e.to_string()))?;
    drop(file);

    if let Some(exp) = expected_total
        && downloaded_bytes < exp
    {
        return Err(ResumableError::Transient(format!(
            "truncated download ({downloaded_bytes}/{exp} bytes)"
        )));
    }
    if let Some(exp_size) = opts.expected_size
        && downloaded_bytes != exp_size
    {
        let _ = std::fs::remove_file(opts.partial_path);
        return Err(ResumableError::Transient(format!(
            "size mismatch ({downloaded_bytes}/{exp_size} bytes)"
        )));
    }
    if let Some(expected_hash) = opts.expected_sha256
        && !hex(&hasher.finalize()).eq_ignore_ascii_case(expected_hash)
    {
        let _ = std::fs::remove_file(opts.partial_path);
        return Err(ResumableError::Transient("checksum mismatch".into()));
    }

    report_progress(downloaded_bytes, on_progress);
    Ok(())
}

fn hash_prefix(
    path: &Path,
    prefix_len: u64,
    hasher: &mut Sha256,
    cancel: Option<&Arc<AtomicBool>>,
) -> Result<(), ResumableError> {
    let mut file =
        std::fs::File::open(path).map_err(|e| ResumableError::Transient(e.to_string()))?;
    let mut buf = vec![0u8; CHUNK];
    let mut remaining = prefix_len;
    while remaining > 0 {
        if cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(ResumableError::Cancelled);
        }
        let want = (remaining as usize).min(buf.len());
        let n = file
            .read(&mut buf[..want])
            .map_err(|e| ResumableError::Transient(e.to_string()))?;
        if n == 0 {
            return Err(ResumableError::CorruptRange);
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Ok(())
}

/// Returns `true` when `bytes` starts with an HTML document marker (`<html` or `<!doc`).
pub fn looks_like_html(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(64)];
    let prefix = String::from_utf8_lossy(sample)
        .trim_start()
        .to_ascii_lowercase();
    prefix.starts_with("<html") || prefix.starts_with("<!doc")
}

fn is_html_content_type<B>(resp: &ureq::http::Response<B>) -> bool {
    resp.headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"))
}

/// Parse an HTTP `Content-Range: bytes <start>-<end>/<total| *>` header into `(start, Option<total>)`.
fn parse_content_range(raw: &str) -> Option<(u64, Option<u64>)> {
    let body = raw.trim().strip_prefix("bytes ")?;
    let (range, total_str) = body.split_once('/')?;
    let (start_str, _end_str) = range.split_once('-')?;
    let start = start_str.trim().parse::<u64>().ok()?;
    let total = if total_str.trim() == "*" {
        None
    } else {
        Some(total_str.trim().parse::<u64>().ok()?)
    };
    Some((start, total))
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

    #[test]
    fn probe_and_download_skips_html_resumes_and_verifies_streaming_sha256() {
        let payload = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let expected_hash = hex(&Sha256::digest(payload));

        let html_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let html_url = format!("http://{}/bad", html_listener.local_addr().unwrap());
        let html_server = std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((mut s, _)) = html_listener.accept() {
                    let _ = s.read(&mut [0; 1024]);
                    let _ = s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 13\r\nConnection: close\r\n\r\n<html>404</html>",
                    );
                }
            }
        });

        let good_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let good_url = format!("http://{}/good", good_listener.local_addr().unwrap());
        let good_server = std::thread::spawn(move || {
            // 1) Probe Range: bytes=0-0
            let (mut s, _) = good_listener.accept().unwrap();
            let _ = s.read(&mut [0; 1024]);
            write!(
                s,
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/{}\r\nContent-Length: 1\r\nConnection: close\r\n\r\n",
                payload.len()
            )
            .unwrap();
            s.write_all(&payload[..1]).unwrap();
            drop(s);

            // 2) Resume from offset 10
            let (mut s, _) = good_listener.accept().unwrap();
            let mut req_buf = [0u8; 2048];
            let n = s.read(&mut req_buf).unwrap();
            let req = String::from_utf8_lossy(&req_buf[..n]);
            assert!(
                req.to_ascii_lowercase().contains("range: bytes=10-"),
                "{req}"
            );
            let tail = &payload[10..];
            write!(
                s,
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 10-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len() - 1,
                payload.len(),
                tail.len()
            )
            .unwrap();
            s.write_all(tail).unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("model.part");
        std::fs::write(&partial, &payload[..10]).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let net = NetworkProxy::default();
        let opts = ProbeDownloadOptions {
            proxy: &net,
            partial_path: &partial,
            estimated_bytes: payload.len() as u64,
            expected_size: Some(payload.len() as u64),
            expected_sha256: Some(&expected_hash),
            max_bytes: 1024 * 1024,
            probe_fastest: true,
            probe_timeout: Duration::from_secs(2),
            connect_timeout: Duration::from_secs(2),
            recv_timeout: Duration::from_secs(2),
        };
        let cands = vec![
            DownloadCandidate {
                label: "html".into(),
                url: html_url,
                via_proxy: false,
            },
            DownloadCandidate {
                label: "good".into(),
                url: good_url,
                via_proxy: false,
            },
        ];
        probe_and_download(cands, &opts, Some(&cancel), |_| {}).unwrap();
        assert_eq!(std::fs::read(&partial).unwrap(), payload);
        good_server.join().unwrap();
        drop(html_server);
    }

    #[test]
    fn probe_and_download_cancels_without_waiting_on_slow_mirror() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/slow", listener.local_addr().unwrap());
        let _server = std::thread::spawn(move || {
            let (_s, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(5));
        });
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let url2 = format!("http://{}/slow2", listener2.local_addr().unwrap());
        let _server2 = std::thread::spawn(move || {
            let (_s, _) = listener2.accept().unwrap();
            std::thread::sleep(Duration::from_secs(5));
        });

        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("slow.part");
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            cancel_bg.store(true, Ordering::Release);
        });
        let net = NetworkProxy::default();
        let opts = ProbeDownloadOptions {
            proxy: &net,
            partial_path: &partial,
            estimated_bytes: 100,
            expected_size: None,
            expected_sha256: None,
            max_bytes: 1024,
            probe_fastest: true,
            probe_timeout: Duration::from_secs(5),
            connect_timeout: Duration::from_secs(5),
            recv_timeout: Duration::from_secs(5),
        };
        let started = Instant::now();
        let res = probe_and_download(
            vec![
                DownloadCandidate {
                    label: "s1".into(),
                    url,
                    via_proxy: false,
                },
                DownloadCandidate {
                    label: "s2".into(),
                    url: url2,
                    via_proxy: false,
                },
            ],
            &opts,
            Some(&cancel),
            |_| {},
        );
        assert_eq!(res, Err(FetchError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn probe_and_download_times_out_stalled_body_and_fails_over() {
        use std::io::{Read as _, Write as _};

        let payload = b"recovered-after-body-stall";
        let expected_hash = hex(&Sha256::digest(payload));

        // First mirror sends 200 OK headers and then stalls forever without sending body bytes.
        let stalled_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stalled_url = format!("http://{}/asset", stalled_listener.local_addr().unwrap());
        let stalled_server = std::thread::spawn(move || {
            let (mut s, _) = stalled_listener.accept().unwrap();
            let mut req = [0u8; 512];
            let _ = s.read(&mut req);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            let _ = s.write_all(resp.as_bytes());
            std::thread::sleep(Duration::from_secs(5));
        });

        let good_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let good_url = format!("http://{}/asset", good_listener.local_addr().unwrap());
        let good_server = std::thread::spawn(move || {
            let (mut s, _) = good_listener.accept().unwrap();
            let mut req = [0u8; 512];
            let _ = s.read(&mut req);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            s.write_all(resp.as_bytes()).unwrap();
            s.write_all(payload).unwrap();
        });

        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("asset.part");
        let net = NetworkProxy::default();
        let opts = ProbeDownloadOptions {
            proxy: &net,
            partial_path: &partial,
            estimated_bytes: payload.len() as u64,
            expected_size: Some(payload.len() as u64),
            expected_sha256: Some(&expected_hash),
            max_bytes: 1024 * 1024,
            probe_fastest: false,
            probe_timeout: Duration::from_millis(250),
            connect_timeout: Duration::from_millis(250),
            recv_timeout: Duration::from_millis(250),
        };
        let started = Instant::now();
        probe_and_download(
            vec![
                DownloadCandidate {
                    label: "stalled-body".into(),
                    url: stalled_url,
                    via_proxy: false,
                },
                DownloadCandidate {
                    label: "good".into(),
                    url: good_url,
                    via_proxy: false,
                },
            ],
            &opts,
            None,
            |_| {},
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(std::fs::read(&partial).unwrap(), payload);
        good_server.join().unwrap();
        drop(stalled_server);
    }
}
