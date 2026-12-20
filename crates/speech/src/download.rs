//! Network-aware, resumable background downloader and `.tar.bz2` extractor/importer
//! for managed speech models.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Duration;

use bzip2::read::BzDecoder;
use nanatype_net::mirror::{
    DownloadCandidate, FetchError, ProbeDownloadOptions, ProbeDownloadStage, probe_and_download,
};
use nanatype_net::proxy::{NetworkProxy, resolve_network_proxy};
use tar::Archive;

use crate::{
    Error, Result, SpeechDownloadSource, SpeechModelPreset,
    catalog::{self, AssetMirrors, GITHUB_MIRRORS, ModelPaths, ModelStatus},
    perf,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RECV_TIMEOUT: Duration = Duration::from_secs(30);
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_DOWNLOAD_BYTES: u64 = 2 * 1024 * 1024 * 1024;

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
    /// The app's one proxy setting: a transport proxy or a GitHub mirror
    /// prefix; empty uses the environment and system proxy.
    pub proxy: String,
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

    let net = resolve_network_proxy(&[&opts.proxy]);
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
                Some(catalog::SILERO_VAD_ESTIMATED_BYTES),
                Some(catalog::SILERO_VAD_SHA256),
                preset,
                cancel,
                &on_progress,
            )?;
            nanatype_platform::fs::rename_atomic_part(&vad_part, &vad_dest)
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
        Some(est),
        Some(catalog::preset_sha256(preset)),
        preset,
        cancel,
        &on_progress,
    )?;

    if cancel.load(Ordering::Acquire) {
        return Err(Error::key("speech-download-cancelled"));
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
) -> Vec<DownloadCandidate> {
    let mut out = Vec::new();
    let push_unique = |list: &mut Vec<DownloadCandidate>, cand: DownloadCandidate| {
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
            DownloadCandidate {
                label: "Custom Mirror".into(),
                url: format!("{prefix}{}", mirrors.github_url),
                via_proxy: false,
            },
        );
    }

    if net.transport_proxy.is_some() {
        push_unique(
            &mut out,
            DownloadCandidate {
                label: "Proxy -> GitHub".into(),
                url: mirrors.github_url.into(),
                via_proxy: true,
            },
        );
    }

    let push_github = |out: &mut Vec<DownloadCandidate>| {
        push_unique(
            out,
            DownloadCandidate {
                label: "GitHub".into(),
                url: mirrors.github_url.into(),
                via_proxy: false,
            },
        );
    };
    let push_mirrors = |out: &mut Vec<DownloadCandidate>| {
        for (label, url) in mirrors.direct_china_mirrors {
            push_unique(
                out,
                DownloadCandidate {
                    label: (*label).into(),
                    url: (*url).into(),
                    via_proxy: false,
                },
            );
        }
        for (label, prefix) in GITHUB_MIRRORS {
            push_unique(
                out,
                DownloadCandidate {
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

#[allow(clippy::too_many_arguments)]
fn download_with_candidates(
    mirrors: &AssetMirrors,
    source: SpeechDownloadSource,
    net: &NetworkProxy,
    dest_part: &Path,
    estimated_bytes: u64,
    expected_size: Option<u64>,
    expected_sha256: Option<&str>,
    preset: SpeechModelPreset,
    cancel: &Arc<AtomicBool>,
    on_progress: &impl Fn(DownloadProgress),
) -> Result<()> {
    let candidates = build_candidates(mirrors, source, net);
    let opts = ProbeDownloadOptions {
        proxy: net,
        partial_path: dest_part,
        estimated_bytes,
        expected_size,
        expected_sha256,
        max_bytes: MAX_DOWNLOAD_BYTES,
        probe_fastest: source == SpeechDownloadSource::Auto && net.custom_mirror_prefix.is_none(),
        probe_timeout: PROBE_TIMEOUT,
        connect_timeout: CONNECT_TIMEOUT,
        recv_timeout: RECV_TIMEOUT,
    };
    probe_and_download(candidates, &opts, Some(cancel), |p| {
        on_progress(DownloadProgress {
            preset,
            stage: match p.stage {
                ProbeDownloadStage::Probing => DownloadStage::Probing,
                ProbeDownloadStage::Downloading => DownloadStage::Downloading,
            },
            downloaded_bytes: p.downloaded_bytes,
            total_bytes: p.total_bytes,
            bytes_per_sec: p.bytes_per_sec,
            source_label: p.source_label.to_owned(),
        });
    })
    .map_err(|err| match err {
        FetchError::Cancelled => Error::key("speech-download-cancelled"),
        FetchError::Io(msg) | FetchError::Message(msg) => {
            Error::detail("speech-download-failed", msg)
        }
    })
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
    fn orders_download_candidates_by_source_and_custom_mirror() {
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
    fn rejects_checksum_mismatch_before_finalizing_vad_or_archive() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut req = [0u8; 1024];
                let _ = stream.read(&mut req);
                let body = b"corrupt archive bytes";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
                stream.write_all(body).unwrap();
            }
        });

        let tmp = tempfile::tempdir().unwrap();
        let part = tmp.path().join("silero_vad.onnx.part");
        let dest = tmp.path().join("silero_vad.onnx");
        let net = NetworkProxy {
            transport_proxy: None,
            custom_mirror_prefix: None,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let err = probe_and_download(
            vec![DownloadCandidate {
                label: "Mock".into(),
                url: format!("http://{addr}/silero_vad.onnx"),
                via_proxy: false,
            }],
            &ProbeDownloadOptions {
                proxy: &net,
                partial_path: &part,
                estimated_bytes: 21,
                expected_size: Some(21),
                expected_sha256: Some(catalog::SILERO_VAD_SHA256),
                max_bytes: MAX_DOWNLOAD_BYTES,
                probe_fastest: false,
                probe_timeout: PROBE_TIMEOUT,
                connect_timeout: CONNECT_TIMEOUT,
                recv_timeout: RECV_TIMEOUT,
            },
            Some(&cancel),
            |_| {},
        )
        .unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"), "{err:?}");
        assert!(!dest.exists());
        // Second request with wrong size also rejected before renaming.
        let part2 = tmp.path().join("model.tar.bz2.part");
        let err2 = probe_and_download(
            vec![DownloadCandidate {
                label: "Mock".into(),
                url: format!("http://{addr}/model.tar.bz2"),
                via_proxy: false,
            }],
            &ProbeDownloadOptions {
                proxy: &net,
                partial_path: &part2,
                estimated_bytes: 999,
                expected_size: Some(999),
                expected_sha256: None,
                max_bytes: MAX_DOWNLOAD_BYTES,
                probe_fastest: false,
                probe_timeout: PROBE_TIMEOUT,
                connect_timeout: CONNECT_TIMEOUT,
                recv_timeout: RECV_TIMEOUT,
            },
            Some(&cancel),
            |_| {},
        )
        .unwrap_err();
        assert!(err2.to_string().contains("size mismatch"), "{err2:?}");
        server.join().unwrap();
    }

    #[test]
    fn probe_and_download_respects_via_proxy_and_joins_threads() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        let proxy_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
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
            // ureq sends one CONNECT + Range 0-0 probe, then one CONNECT + GET download.
            for expected_body in [&b"x"[..], &b"xyz"[..]] {
                let (mut stream, _) = proxy_listener.accept().unwrap();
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
                if expected_body.len() == 1 {
                    stream
                        .write_all(
                            b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/3\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx",
                        )
                        .unwrap();
                } else {
                    stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nxyz",
                        )
                        .unwrap();
                }
            }
        });

        let dead = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_port = dead.local_addr().unwrap().port();
        drop(dead);

        let net = resolve_network_proxy(&[&format!("http://{proxy_addr}")]);
        assert!(net.transport_proxy.is_some());
        let candidates = vec![
            DownloadCandidate {
                label: "DeadDirect".into(),
                url: format!("http://127.0.0.1:{dead_port}/model.tar.bz2"),
                via_proxy: false,
            },
            DownloadCandidate {
                label: "Proxy".into(),
                url: "http://github.invalid/model.tar.bz2".into(),
                via_proxy: true,
            },
        ];
        let tmp = tempfile::tempdir().unwrap();
        let part = tmp.path().join("model.tar.bz2.part");
        let cancel = Arc::new(AtomicBool::new(false));
        let last_label = Mutex::new(String::new());
        probe_and_download(
            candidates,
            &ProbeDownloadOptions {
                proxy: &net,
                partial_path: &part,
                estimated_bytes: 3,
                expected_size: Some(3),
                expected_sha256: None,
                max_bytes: MAX_DOWNLOAD_BYTES,
                probe_fastest: true,
                probe_timeout: PROBE_TIMEOUT,
                connect_timeout: CONNECT_TIMEOUT,
                recv_timeout: RECV_TIMEOUT,
            },
            Some(&cancel),
            |p| {
                if !p.source_label.is_empty() {
                    *last_label.lock().unwrap() = p.source_label.to_owned();
                }
            },
        )
        .unwrap();
        assert_eq!(*last_label.lock().unwrap(), "Proxy");
        assert_eq!(std::fs::read(&part).unwrap(), b"xyz");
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
