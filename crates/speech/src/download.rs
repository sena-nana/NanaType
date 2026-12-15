//! Network-aware, resumable background downloader and `.tar.bz2` extractor/importer
//! for managed speech models.

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

use bzip2::read::BzDecoder;
use crossbeam_channel::{after, bounded, select};
use nanatype_net::mirror::verify_file_sha256;
use nanatype_net::proxy::{NetworkProxy, resolve_network_proxy};
use nanatype_settings::{SpeechDownloadSource, SpeechModelPreset};
use tar::Archive;

use crate::{
    Error, Result,
    catalog::{self, AssetMirrors, GITHUB_MIRRORS, ModelPaths, ModelStatus},
    perf,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RECV_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const CHUNK_SIZE: usize = 64 * 1024;

static EXTRACT_SEQ: AtomicU64 = AtomicU64::new(1);

struct InFlightGuard {
    key: (PathBuf, String),
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let (lock, cv) = in_flight_registry();
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&self.key);
        cv.notify_all();
    }
}

type InFlightRegistry = (Mutex<BTreeSet<(PathBuf, String)>>, Condvar);

fn in_flight_registry() -> &'static InFlightRegistry {
    static REGISTRY: OnceLock<InFlightRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| (Mutex::new(BTreeSet::new()), Condvar::new()))
}

fn acquire_in_flight(data_dir: &Path, key: &str, cancel: &AtomicBool) -> Result<InFlightGuard> {
    let entry = (data_dir.to_path_buf(), key.to_owned());
    let (lock, cv) = in_flight_registry();
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    while guard.contains(&entry) {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::key("speech-download-cancelled"));
        }
        let (next_guard, _) = cv
            .wait_timeout(guard, Duration::from_millis(100))
            .unwrap_or_else(|e| e.into_inner());
        guard = next_guard;
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::key("speech-download-cancelled"));
    }
    guard.insert(entry.clone());
    Ok(InFlightGuard { key: entry })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DownloadOptions {
    pub source: SpeechDownloadSource,
    pub proxy_or_mirror: String,
    pub fallback_proxy: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStage {
    Probing,
    Downloading,
    Extracting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadProgress {
    pub preset: SpeechModelPreset,
    pub stage: DownloadStage,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub bytes_per_sec: u64,
    pub source_label: String,
}

impl DownloadProgress {
    pub fn percent(&self) -> u64 {
        self.downloaded_bytes
            .saturating_mul(100)
            .checked_div(self.total_bytes)
            .unwrap_or(0)
            .min(100)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Candidate {
    label: String,
    url: String,
    via_proxy: bool,
}

enum AttemptError {
    Cancelled,
    CorruptRange,
    Transient(String),
}

/// Ensure `silero_vad.onnx` and the selected managed `preset` exist under
/// `<data_dir>/speech/models/`. Runs safely on a background thread and respects `cancel`.
pub fn ensure_preset_downloaded(
    data_dir: &Path,
    preset: SpeechModelPreset,
    opts: &DownloadOptions,
    cancel: &Arc<AtomicBool>,
    on_progress: impl Fn(DownloadProgress),
) -> Result<ModelPaths> {
    perf::lower_current_thread_priority();
    if cancel.load(Ordering::Acquire) {
        return Err(Error::key("speech-download-cancelled"));
    }

    let net = resolve_network_proxy(&[&opts.proxy_or_mirror, &opts.fallback_proxy]);
    let tmp_root = catalog::models_root(data_dir).join(".tmp");
    std::fs::create_dir_all(&tmp_root).map_err(|e| Error::detail("speech-download-failed", e))?;

    if !catalog::silero_vad_ready(data_dir) {
        let _vad_lock = acquire_in_flight(data_dir, "silero-vad", cancel)?;
        if !catalog::silero_vad_ready(data_dir) {
            let vad_dest = catalog::silero_vad_path(data_dir);
            if let Some(parent) = vad_dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| Error::detail("speech-download-failed", e))?;
            }
            let vad_part = tmp_root.join("silero_vad.onnx.part");
            download_with_candidates(
                &catalog::silero_vad_mirrors(),
                opts.source,
                &net,
                &vad_part,
                catalog::SILERO_VAD_ESTIMATED_BYTES,
                preset,
                cancel,
                &on_progress,
            )?;
            validate_downloaded_vad_file(&vad_part)?;
            if vad_dest.exists() {
                let _ = std::fs::remove_file(&vad_dest);
            }
            std::fs::rename(&vad_part, &vad_dest)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
        }
    }

    if let ModelStatus::Ready(paths) = catalog::preset_status(data_dir, preset) {
        return Ok(paths);
    }

    let slug = catalog::preset_slug(preset);
    let _preset_lock = acquire_in_flight(data_dir, slug, cancel)?;
    if let ModelStatus::Ready(paths) = catalog::preset_status(data_dir, preset) {
        return Ok(paths);
    }

    let archive_part = tmp_root.join(format!("{slug}.tar.bz2.part"));
    let est = catalog::preset_estimated_bytes(preset);

    download_with_candidates(
        &catalog::preset_mirrors(preset),
        opts.source,
        &net,
        &archive_part,
        est,
        preset,
        cancel,
        &on_progress,
    )?;

    if cancel.load(Ordering::Acquire) {
        return Err(Error::key("speech-download-cancelled"));
    }
    if let Err(err) = verify_downloaded_archive(&archive_part, preset) {
        let _ = std::fs::remove_file(&archive_part);
        return Err(err);
    }
    on_progress(DownloadProgress {
        preset,
        stage: DownloadStage::Extracting,
        downloaded_bytes: est,
        total_bytes: est,
        bytes_per_sec: 0,
        source_label: String::new(),
    });

    let res = install_archive_internal(&archive_part, data_dir, preset, cancel);
    // Remove finished archive staging file after extraction attempts so a broken download
    // does not loop endlessly on retries, while partial interrupted downloads kept `.part`.
    let _ = std::fs::remove_file(&archive_part);
    res
}

/// Offline installer: validate and extract a user-supplied `.tar.bz2` archive into
/// `<data_dir>/speech/models/<preset>/`.
pub fn import_preset_archive(
    archive_path: &Path,
    data_dir: &Path,
    preset: SpeechModelPreset,
    cancel: &Arc<AtomicBool>,
) -> Result<ModelPaths> {
    perf::lower_current_thread_priority();
    if cancel.load(Ordering::Acquire) {
        return Err(Error::key("speech-download-cancelled"));
    }
    if !archive_path.is_file() {
        return Err(Error::key("speech-model-invalid"));
    }
    let _preset_lock = acquire_in_flight(data_dir, catalog::preset_slug(preset), cancel)?;
    install_archive_internal(archive_path, data_dir, preset, cancel)
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(64)];
    let prefix = String::from_utf8_lossy(sample)
        .trim_start()
        .to_ascii_lowercase();
    prefix.starts_with("<html") || prefix.starts_with("<!doc")
}

fn validate_downloaded_vad_file(path: &Path) -> Result<()> {
    let meta = std::fs::metadata(path).map_err(|_| Error::key("speech-model-invalid"))?;
    if meta.len() <= 100_000 {
        let _ = std::fs::remove_file(path);
        return Err(Error::key("speech-model-invalid"));
    }
    let mut f = std::fs::File::open(path).map_err(|_| Error::key("speech-model-invalid"))?;
    let mut head = [0u8; 64];
    let n = f
        .read(&mut head)
        .map_err(|_| Error::key("speech-model-invalid"))?;
    drop(f);
    if looks_like_html(&head[..n]) {
        let _ = std::fs::remove_file(path);
        return Err(Error::key("speech-model-invalid"));
    }
    if !verify_file_sha256(
        path,
        catalog::SILERO_VAD_SHA256,
        Some(catalog::SILERO_VAD_ESTIMATED_BYTES),
    ) {
        let _ = std::fs::remove_file(path);
        return Err(Error::detail("speech-download-failed", "checksum mismatch"));
    }
    Ok(())
}

fn verify_downloaded_archive(path: &Path, preset: SpeechModelPreset) -> Result<()> {
    let expected_sha256 = catalog::preset_sha256(preset);
    let expected_size = catalog::preset_estimated_bytes(preset);
    if !verify_file_sha256(path, expected_sha256, Some(expected_size)) {
        return Err(Error::detail("speech-download-failed", "checksum mismatch"));
    }
    Ok(())
}

fn install_archive_internal(
    archive_path: &Path,
    data_dir: &Path,
    preset: SpeechModelPreset,
    cancel: &Arc<AtomicBool>,
) -> Result<ModelPaths> {
    let tmp_root = catalog::models_root(data_dir).join(".tmp");
    std::fs::create_dir_all(&tmp_root).map_err(|e| Error::detail("speech-download-failed", e))?;
    let seq = EXTRACT_SEQ.fetch_add(1, Ordering::Relaxed);
    let extract_dir = tmp_root.join(format!("{}-extract-{seq}", catalog::preset_slug(preset)));
    let _ = std::fs::remove_dir_all(&extract_dir);

    let res = (|| -> Result<ModelPaths> {
        extract_tar_bz2_safe(archive_path, &extract_dir, cancel)?;
        if cancel.load(Ordering::Acquire) {
            return Err(Error::key("speech-download-cancelled"));
        }
        if catalog::validate_preset_dir(&extract_dir, preset).is_none() {
            return Err(Error::key("speech-model-invalid"));
        }
        let final_dir = catalog::preset_dir(data_dir, preset);
        if final_dir.exists() {
            std::fs::remove_dir_all(&final_dir)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
        }
        if let Some(parent) = final_dir.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
        }
        std::fs::rename(&extract_dir, &final_dir)
            .map_err(|e| Error::detail("speech-download-failed", e))?;
        catalog::validate_preset_dir(&final_dir, preset)
            .ok_or_else(|| Error::key("speech-model-invalid"))
    })();

    let _ = std::fs::remove_dir_all(&extract_dir);
    res
}

fn build_candidates(
    mirrors: &AssetMirrors,
    source: SpeechDownloadSource,
    net: &NetworkProxy,
) -> Vec<Candidate> {
    let mut out = Vec::new();
    let push_unique = |list: &mut Vec<Candidate>, cand: Candidate| {
        if !list
            .iter()
            .any(|c| c.url == cand.url && c.via_proxy == cand.via_proxy)
        {
            list.push(cand);
        }
    };

    if let Some(prefix) = &net.custom_mirror_prefix {
        push_unique(
            &mut out,
            Candidate {
                label: "Custom Mirror".into(),
                url: format!("{prefix}{}", mirrors.github_url),
                via_proxy: false,
            },
        );
    }

    if net.transport_proxy.is_some() {
        push_unique(
            &mut out,
            Candidate {
                label: "Proxy -> GitHub".into(),
                url: mirrors.github_url.into(),
                via_proxy: true,
            },
        );
    }

    let push_github = |out: &mut Vec<Candidate>| {
        push_unique(
            out,
            Candidate {
                label: "GitHub".into(),
                url: mirrors.github_url.into(),
                via_proxy: false,
            },
        );
    };
    let push_mirrors = |out: &mut Vec<Candidate>| {
        for (label, url) in mirrors.direct_china_mirrors {
            push_unique(
                out,
                Candidate {
                    label: (*label).into(),
                    url: (*url).into(),
                    via_proxy: false,
                },
            );
        }
        for (label, prefix) in GITHUB_MIRRORS {
            push_unique(
                out,
                Candidate {
                    label: (*label).into(),
                    url: format!("{prefix}{}", mirrors.github_url),
                    via_proxy: false,
                },
            );
        }
    };

    match source {
        SpeechDownloadSource::Direct => {
            push_github(&mut out);
            push_mirrors(&mut out);
        }
        SpeechDownloadSource::ChinaMirror | SpeechDownloadSource::Auto => {
            push_mirrors(&mut out);
            push_github(&mut out);
        }
    }

    out
}

fn build_agent(proxy: Option<&ureq::Proxy>, timeout_recv: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(timeout_recv))
        .http_status_as_error(false)
        .proxy(proxy.cloned())
        .user_agent(concat!("NanaType/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn build_probe_agent(proxy: Option<&ureq::Proxy>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(PROBE_TIMEOUT))
        .timeout_connect(Some(PROBE_TIMEOUT))
        .timeout_recv_response(Some(PROBE_TIMEOUT))
        .http_status_as_error(false)
        .proxy(proxy.cloned())
        .user_agent(concat!("NanaType/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn probe_candidates(
    candidates: Vec<Candidate>,
    net: &NetworkProxy,
    preset: SpeechModelPreset,
    estimated_bytes: u64,
    cancel: &Arc<AtomicBool>,
    on_progress: &impl Fn(DownloadProgress),
) -> Vec<Candidate> {
    if candidates.len() <= 1 {
        return candidates;
    }
    on_progress(DownloadProgress {
        preset,
        stage: DownloadStage::Probing,
        downloaded_bytes: 0,
        total_bytes: estimated_bytes,
        bytes_per_sec: 0,
        source_label: String::new(),
    });

    let direct_probe = build_probe_agent(None);
    let proxy_probe = net
        .transport_proxy
        .as_ref()
        .map(|p| build_probe_agent(Some(p)));

    let count = candidates.len();
    let (tx, rx) = bounded::<(usize, Duration)>(count);
    let mut handles = Vec::with_capacity(count);
    for (idx, cand) in candidates.iter().enumerate() {
        let tx = tx.clone();
        let agent = if cand.via_proxy {
            proxy_probe.as_ref().unwrap_or(&direct_probe).clone()
        } else {
            direct_probe.clone()
        };
        let url = cand.url.clone();
        let cancel_flag = Arc::clone(cancel);
        if let Ok(handle) = std::thread::Builder::new()
            .name(format!("nanatype-speech-probe-{idx}"))
            .spawn(move || {
                if cancel_flag.load(Ordering::Acquire) {
                    return;
                }
                let started = Instant::now();
                if let Ok(resp) = agent.get(&url).header("Range", "bytes=0-0").call() {
                    let code = resp.status().as_u16();
                    if (code == 200 || code == 206) && !is_html_content_type(&resp) {
                        let mut one = [0u8; 1];
                        let mut r = resp.into_body().into_reader();
                        if r.read(&mut one).is_ok() {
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

    let deadline = Instant::now() + PROBE_TIMEOUT;
    let mut ranked = Vec::new();
    while ranked.len() < count {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let step = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(120));
        select! {
            recv(rx) -> msg => match msg {
                Ok((idx, elapsed)) => ranked.push((idx, elapsed)),
                Err(_) => break,
            },
            recv(after(step)) -> _ => {}
        }
    }

    for handle in handles {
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
    ordered
}

#[allow(clippy::too_many_arguments)]
fn download_with_candidates(
    mirrors: &AssetMirrors,
    source: SpeechDownloadSource,
    net: &NetworkProxy,
    dest_part: &Path,
    estimated_bytes: u64,
    preset: SpeechModelPreset,
    cancel: &Arc<AtomicBool>,
    on_progress: &impl Fn(DownloadProgress),
) -> Result<()> {
    let mut candidates = build_candidates(mirrors, source, net);
    if source == SpeechDownloadSource::Auto && net.custom_mirror_prefix.is_none() {
        candidates = probe_candidates(
            candidates,
            net,
            preset,
            estimated_bytes,
            cancel,
            on_progress,
        );
    }

    let direct_agent = build_agent(None, RECV_TIMEOUT);
    let proxy_agent = net
        .transport_proxy
        .as_ref()
        .map(|p| build_agent(Some(p), RECV_TIMEOUT));

    let mut errors = Vec::new();
    for cand in candidates {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::key("speech-download-cancelled"));
        }
        let agent = if cand.via_proxy {
            proxy_agent.as_ref().unwrap_or(&direct_agent)
        } else {
            &direct_agent
        };

        // Allow one clean restart if a stale `.part` triggers HTTP 416.
        for attempt in 0..2 {
            match download_one_resumable(
                agent,
                &cand.url,
                &cand.label,
                dest_part,
                estimated_bytes,
                preset,
                cancel,
                on_progress,
            ) {
                Ok(()) => return Ok(()),
                Err(AttemptError::Cancelled) => {
                    return Err(Error::key("speech-download-cancelled"));
                }
                Err(AttemptError::CorruptRange) if attempt == 0 => {
                    let _ = std::fs::remove_file(dest_part);
                    continue;
                }
                Err(AttemptError::CorruptRange) => {
                    let _ = std::fs::remove_file(dest_part);
                    errors.push(format!("{}: HTTP 416", cand.label));
                    break;
                }
                Err(AttemptError::Transient(msg)) => {
                    errors.push(format!("{}: {msg}", cand.label));
                    break;
                }
            }
        }
    }

    Err(Error::detail("speech-download-failed", errors.join("; ")))
}

#[allow(clippy::too_many_arguments)]
fn download_one_resumable(
    agent: &ureq::Agent,
    url: &str,
    source_label: &str,
    dest_part: &Path,
    estimated_bytes: u64,
    preset: SpeechModelPreset,
    cancel: &Arc<AtomicBool>,
    on_progress: &impl Fn(DownloadProgress),
) -> std::result::Result<(), AttemptError> {
    let existing_len = std::fs::metadata(dest_part).map_or(0, |m| m.len());
    let mut req = agent.get(url);
    if existing_len > 0 {
        req = req.header("Range", format!("bytes={existing_len}-"));
    }
    let response = req
        .call()
        .map_err(|e| AttemptError::Transient(e.to_string()))?;

    let status = response.status().as_u16();
    if status == 416 {
        return Err(AttemptError::CorruptRange);
    }
    if status != 200 && status != 206 {
        return Err(AttemptError::Transient(format!("HTTP {status}")));
    }
    if is_html_content_type(&response) {
        return Err(AttemptError::Transient("unexpected HTML response".into()));
    }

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

    let (mut downloaded_bytes, total_bytes, expected_total, mut file) = if status == 206
        && existing_len > 0
    {
        let Some((start, total_opt)) = content_range else {
            return Err(AttemptError::Transient(
                "missing or invalid Content-Range on 206".into(),
            ));
        };
        if start != existing_len {
            return Err(AttemptError::CorruptRange);
        }
        let exact = total_opt.or_else(|| content_length.map(|cl| existing_len.saturating_add(cl)));
        let total = exact.unwrap_or(estimated_bytes);
        let file = OpenOptions::new()
            .append(true)
            .open(dest_part)
            .map_err(|e| AttemptError::Transient(e.to_string()))?;
        (existing_len, total, exact, file)
    } else {
        let total = content_length.unwrap_or(estimated_bytes);
        let file =
            std::fs::File::create(dest_part).map_err(|e| AttemptError::Transient(e.to_string()))?;
        (0u64, total, content_length, file)
    };

    let mut reader = response
        .into_body()
        .into_with_config()
        .limit(MAX_DOWNLOAD_BYTES)
        .reader();
    let mut buf = vec![0u8; CHUNK_SIZE];
    let started_at = Instant::now();
    let initial_bytes = downloaded_bytes;
    let mut last_report = Instant::now() - Duration::from_secs(1);

    let report_progress = |downloaded: u64| {
        let secs = started_at.elapsed().as_secs_f64().max(0.05);
        let bytes_per_sec = ((downloaded.saturating_sub(initial_bytes)) as f64 / secs)
            .round()
            .max(0.0) as u64;
        on_progress(DownloadProgress {
            preset,
            stage: DownloadStage::Downloading,
            downloaded_bytes: downloaded,
            total_bytes: total_bytes.max(downloaded),
            bytes_per_sec,
            source_label: source_label.to_owned(),
        });
    };

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(AttemptError::Cancelled);
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| AttemptError::Transient(e.to_string()))?;
        if n == 0 {
            break;
        }
        if downloaded_bytes == 0 && looks_like_html(&buf[..n]) {
            drop(file);
            let _ = std::fs::remove_file(dest_part);
            return Err(AttemptError::Transient("unexpected HTML payload".into()));
        }
        file.write_all(&buf[..n])
            .map_err(|e| AttemptError::Transient(e.to_string()))?;
        downloaded_bytes += n as u64;
        if last_report.elapsed() >= Duration::from_millis(150) {
            report_progress(downloaded_bytes);
            last_report = Instant::now();
        }
    }

    file.flush()
        .map_err(|e| AttemptError::Transient(e.to_string()))?;
    if let Some(exp) = expected_total
        && downloaded_bytes < exp
    {
        return Err(AttemptError::Transient(format!(
            "truncated download ({downloaded_bytes}/{exp} bytes)"
        )));
    }
    report_progress(downloaded_bytes);
    Ok(())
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

/// Unpack a `.tar.bz2` archive into `dest_dir`, stripping a shared single root
/// directory if present and rejecting any path traversal or non-regular entries.
pub fn extract_tar_bz2_safe(
    archive_path: &Path,
    dest_dir: &Path,
    cancel: &Arc<AtomicBool>,
) -> Result<()> {
    let file = std::fs::File::open(archive_path)
        .map_err(|e| Error::detail("speech-download-failed", e))?;
    let decoder = BzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    std::fs::create_dir_all(dest_dir).map_err(|e| Error::detail("speech-download-failed", e))?;

    for entry_res in archive
        .entries()
        .map_err(|e| Error::detail("speech-download-failed", e))?
    {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::key("speech-download-cancelled"));
        }
        let mut entry = entry_res.map_err(|e| Error::detail("speech-download-failed", e))?;
        let raw_path = entry
            .path()
            .map_err(|e| Error::detail("speech-download-failed", e))?
            .into_owned();
        let rel = sanitize_archive_path(&raw_path)?;
        let Some(rel) = rel else {
            continue;
        };
        let target = dest_dir.join(rel);
        let ty = entry.header().entry_type();
        if ty.is_dir() {
            std::fs::create_dir_all(&target)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
        } else if ty.is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| Error::detail("speech-download-failed", e))?;
            }
            let mut out = std::fs::File::create(&target)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
        }
    }
    unwrap_single_root_dir(dest_dir)?;
    Ok(())
}

fn unwrap_single_root_dir(dest_dir: &Path) -> Result<()> {
    // Unwrap up to 4 nested wrapper directories (e.g. `wrapper/sherpa-onnx-whisper-base/`).
    for _ in 0..4 {
        let entries: Vec<_> = std::fs::read_dir(dest_dir)
            .map_err(|e| Error::detail("speech-download-failed", e))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|e| Error::detail("speech-download-failed", e))?;
        if entries.len() != 1 {
            return Ok(());
        }
        let top_dir = entries[0].path();
        if !top_dir.is_dir() {
            return Ok(());
        }
        let staging = dest_dir.join(format!(
            "__nt_unwrap_{}",
            EXTRACT_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::rename(&top_dir, &staging)
            .map_err(|e| Error::detail("speech-download-failed", e))?;
        for child_res in
            std::fs::read_dir(&staging).map_err(|e| Error::detail("speech-download-failed", e))?
        {
            let child = child_res.map_err(|e| Error::detail("speech-download-failed", e))?;
            let dst = dest_dir.join(child.file_name());
            std::fs::rename(child.path(), dst)
                .map_err(|e| Error::detail("speech-download-failed", e))?;
        }
        let _ = std::fs::remove_dir(&staging);
    }
    Ok(())
}

fn sanitize_archive_path(raw: &Path) -> Result<Option<PathBuf>> {
    let mut parts = Vec::new();
    for comp in raw.components() {
        match comp {
            Component::Normal(seg) => parts.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::detail(
                    "speech-download-failed",
                    "unsafe path in archive",
                ));
            }
        }
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let mut rel = PathBuf::new();
    for seg in parts {
        rel.push(seg);
    }
    Ok(Some(rel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bzip2::Compression;
    use bzip2::write::BzEncoder;

    fn build_tar_bz2(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut enc = BzEncoder::new(Vec::new(), Compression::fast());
        {
            let mut builder = tar::Builder::new(&mut enc);
            for (name, content) in entries {
                let mut header = tar::Header::new_gnu();
                header.set_size(content.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();
                builder.append_data(&mut header, name, *content).unwrap();
            }
            builder.finish().unwrap();
        }
        enc.finish().unwrap()
    }

    #[test]
    fn extracts_valid_archive_and_strips_top_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("model.tar.bz2");
        let bytes = build_tar_bz2(&[
            ("pkg-root/model.int8.onnx", b"onnx-bytes"),
            ("pkg-root/tokens.txt", b"a 0\n"),
            ("pkg-root/tokenizer/vocab.json", b"{}"),
        ]);
        std::fs::write(&archive, bytes).unwrap();
        let out = tmp.path().join("out");
        let cancel = Arc::new(AtomicBool::new(false));
        extract_tar_bz2_safe(&archive, &out, &cancel).unwrap();
        assert_eq!(
            std::fs::read(out.join("model.int8.onnx")).unwrap(),
            b"onnx-bytes"
        );
        assert_eq!(std::fs::read(out.join("tokens.txt")).unwrap(), b"a 0\n");
        assert_eq!(
            std::fs::read(out.join("tokenizer").join("vocab.json")).unwrap(),
            b"{}"
        );
    }

    #[test]
    fn offline_import_validates_preset_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path();
        let cancel = Arc::new(AtomicBool::new(false));

        let good_archive = tmp.path().join("sensevoice.tar.bz2");
        std::fs::write(
            &good_archive,
            build_tar_bz2(&[
                ("sense-root/model.int8.onnx", b"onnx-data"),
                ("sense-root/tokens.txt", b"tok 0\n"),
            ]),
        )
        .unwrap();

        let paths = import_preset_archive(
            &good_archive,
            data_dir,
            SpeechModelPreset::SenseVoiceInt8,
            &cancel,
        )
        .unwrap();
        assert!(matches!(paths, ModelPaths::SenseVoice { .. }));
        assert!(matches!(
            catalog::preset_status(data_dir, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Ready(_)
        ));

        let wrong_archive = tmp.path().join("wrong.tar.bz2");
        std::fs::write(&wrong_archive, build_tar_bz2(&[("pkg/foo.txt", b"nope")])).unwrap();
        let err = import_preset_archive(
            &wrong_archive,
            data_dir,
            SpeechModelPreset::Qwen3AsrInt8,
            &cancel,
        )
        .unwrap_err();
        assert_eq!(err.key, "speech-model-invalid");
    }

    #[test]
    fn rejects_path_traversal_and_honors_cancel() {
        assert!(sanitize_archive_path(Path::new("../evil")).is_err());
        assert!(sanitize_archive_path(Path::new("pkg/../../evil")).is_err());
        assert!(sanitize_archive_path(Path::new("/abs/path")).is_err());

        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("model.tar.bz2");
        let bytes = build_tar_bz2(&[("pkg-root/a.txt", b"hello")]);
        std::fs::write(&archive, bytes).unwrap();
        let out = tmp.path().join("out");
        let cancel = Arc::new(AtomicBool::new(true));
        let err = extract_tar_bz2_safe(&archive, &out, &cancel).unwrap_err();
        assert_eq!(err.key, "speech-download-cancelled");
    }

    #[test]
    fn parses_content_range_headers_and_orders_candidates() {
        assert_eq!(
            parse_content_range("bytes 1024-2047/4096"),
            Some((1024, Some(4096)))
        );
        assert_eq!(parse_content_range("bytes 0-99/*"), Some((0, None)));
        assert_eq!(parse_content_range("invalid"), None);

        let mirrors = catalog::preset_mirrors(SpeechModelPreset::SenseVoiceInt8);
        let direct = build_candidates(
            &mirrors,
            SpeechDownloadSource::Direct,
            &NetworkProxy {
                transport_proxy: None,
                custom_mirror_prefix: None,
            },
        );
        assert_eq!(direct[0].label, "GitHub");

        let china = build_candidates(
            &mirrors,
            SpeechDownloadSource::ChinaMirror,
            &NetworkProxy {
                transport_proxy: None,
                custom_mirror_prefix: None,
            },
        );
        assert_eq!(china[0].label, "modelscope.cn");

        let custom = build_candidates(
            &mirrors,
            SpeechDownloadSource::Auto,
            &NetworkProxy {
                transport_proxy: None,
                custom_mirror_prefix: Some("https://mirror.example.com/".into()),
            },
        );
        assert_eq!(custom[0].label, "Custom Mirror");
        assert!(
            custom[0]
                .url
                .starts_with("https://mirror.example.com/https://github.com/")
        );
    }

    #[test]
    fn rejects_corrupted_archives_and_vad_before_extraction() {
        let tmp = tempfile::tempdir().unwrap();
        let bad_archive = tmp.path().join("bad.tar.bz2");
        std::fs::write(&bad_archive, b"corrupt archive bytes").unwrap();
        let err =
            verify_downloaded_archive(&bad_archive, SpeechModelPreset::SenseVoiceInt8).unwrap_err();
        assert_eq!(err.key, "speech-download-failed");
        assert!(err.detail.contains("checksum mismatch"));

        let bad_vad = tmp.path().join("silero_vad.onnx");
        std::fs::write(&bad_vad, vec![0x41u8; 150_000]).unwrap();
        let err = validate_downloaded_vad_file(&bad_vad).unwrap_err();
        assert_eq!(err.key, "speech-download-failed");
        assert!(!bad_vad.exists());
    }

    #[test]
    fn probe_candidates_respects_via_proxy_and_joins_threads() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        let proxy_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = proxy_listener.accept().unwrap();
            let read_http_head = |s: &mut std::net::TcpStream| {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 512];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = s.read(&mut chunk).unwrap();
                    assert!(n > 0, "unexpected EOF reading proxy request");
                    buf.extend_from_slice(&chunk[..n]);
                }
                String::from_utf8_lossy(&buf).into_owned()
            };
            let connect_head = read_http_head(&mut stream);
            assert!(
                connect_head.starts_with("CONNECT github.invalid:80 "),
                "unexpected CONNECT request: {connect_head:?}"
            );
            stream
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .unwrap();
            let get_head = read_http_head(&mut stream);
            assert!(
                get_head.starts_with("GET /model.tar.bz2 "),
                "unexpected tunneled GET request: {get_head:?}"
            );
            stream
                .write_all(
                    b"HTTP/1.1 206 Partial Content\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx",
                )
                .unwrap();
        });

        let dead = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = dead.local_addr().unwrap().port();
        drop(dead);

        let net = NetworkProxy {
            transport_proxy: Some(ureq::Proxy::new(&format!("http://{proxy_addr}")).unwrap()),
            custom_mirror_prefix: None,
        };
        let candidates = vec![
            Candidate {
                label: "DeadDirect".into(),
                url: format!("http://127.0.0.1:{dead_port}/model.tar.bz2"),
                via_proxy: false,
            },
            Candidate {
                label: "Proxy".into(),
                url: "http://github.invalid/model.tar.bz2".into(),
                via_proxy: true,
            },
        ];
        let cancel = Arc::new(AtomicBool::new(false));
        let ordered = probe_candidates(
            candidates,
            &net,
            SpeechModelPreset::SenseVoiceInt8,
            100,
            &cancel,
            &|_| {},
        );
        assert_eq!(ordered[0].label, "Proxy");
        server.join().unwrap();
    }

    #[test]
    fn extracts_flat_archive_without_wrapper_dir_and_imports_validly() {
        let tmp = tempfile::tempdir().unwrap();
        let data_dir = tmp.path();
        let cancel = Arc::new(AtomicBool::new(false));

        let flat_archive = tmp.path().join("flat-sensevoice.tar.bz2");
        std::fs::write(
            &flat_archive,
            build_tar_bz2(&[
                ("model.int8.onnx", b"onnx-flat"),
                ("tokens.txt", b"tok 0\n"),
            ]),
        )
        .unwrap();

        let paths = import_preset_archive(
            &flat_archive,
            data_dir,
            SpeechModelPreset::SenseVoiceInt8,
            &cancel,
        )
        .unwrap();
        assert!(matches!(paths, ModelPaths::SenseVoice { .. }));
        assert!(matches!(
            catalog::preset_status(data_dir, SpeechModelPreset::SenseVoiceInt8),
            ModelStatus::Ready(_)
        ));
    }

    #[test]
    fn imports_whisper_base_from_both_flat_and_nested_archives() {
        let tmp = tempfile::tempdir().unwrap();
        let data_flat = tmp.path().join("flat");
        let data_nested = tmp.path().join("nested");
        let cancel = Arc::new(AtomicBool::new(false));

        let flat_archive = tmp.path().join("whisper-flat.tar.bz2");
        std::fs::write(
            &flat_archive,
            build_tar_bz2(&[
                ("base-encoder.int8.onnx", b"enc"),
                ("base-decoder.int8.onnx", b"dec"),
                ("base-tokens.txt", b"tok 0\n"),
            ]),
        )
        .unwrap();
        let flat_paths = import_preset_archive(
            &flat_archive,
            &data_flat,
            SpeechModelPreset::WhisperBaseInt8,
            &cancel,
        )
        .unwrap();
        assert!(matches!(flat_paths, ModelPaths::Whisper { .. }));

        let nested_archive = tmp.path().join("whisper-nested.tar.bz2");
        std::fs::write(
            &nested_archive,
            build_tar_bz2(&[
                (
                    "outer/sherpa-onnx-whisper-base/base-encoder.int8.onnx",
                    b"enc",
                ),
                (
                    "outer/sherpa-onnx-whisper-base/base-decoder.int8.onnx",
                    b"dec",
                ),
                ("outer/sherpa-onnx-whisper-base/base-tokens.txt", b"tok 0\n"),
            ]),
        )
        .unwrap();
        let nested_paths = import_preset_archive(
            &nested_archive,
            &data_nested,
            SpeechModelPreset::WhisperBaseInt8,
            &cancel,
        )
        .unwrap();
        assert!(matches!(nested_paths, ModelPaths::Whisper { .. }));
    }

    #[test]
    fn in_flight_guard_serializes_same_key_and_honors_cancel() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        let cancel_ok = AtomicBool::new(false);
        let guard = acquire_in_flight(dir_a.path(), "test-lock-key", &cancel_ok).unwrap();

        // Different data_dir does not contend on the same slug.
        let other_dir_guard = acquire_in_flight(dir_b.path(), "test-lock-key", &cancel_ok);
        assert!(other_dir_guard.is_ok());
        drop(other_dir_guard);

        let cancel_waiter = Arc::new(AtomicBool::new(false));
        let waiter_flag = cancel_waiter.clone();
        let path_a = dir_a.path().to_path_buf();
        let handle =
            std::thread::spawn(move || acquire_in_flight(&path_a, "test-lock-key", &waiter_flag));

        std::thread::sleep(Duration::from_millis(40));
        cancel_waiter.store(true, Ordering::Release);
        let err = handle.join().unwrap().err().expect("expected cancel error");
        assert_eq!(err.key, "speech-download-cancelled");

        drop(guard);
        let reacquired = acquire_in_flight(dir_a.path(), "test-lock-key", &cancel_ok);
        assert!(reacquired.is_ok());
    }
}
