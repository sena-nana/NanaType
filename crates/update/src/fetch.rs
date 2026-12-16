use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nanatype_net::http::{
    HttpClient, HttpClientOptions, HttpError, ProxySource, RedirectPolicy, UrlPolicy,
};
use nanatype_net::mirror::{
    BUILTIN_GITHUB_MIRRORS, DownloadCandidate, FetchError, ProbeDownloadOptions,
    normalize_mirror_prefix, probe_and_download,
};
use nanatype_net::proxy::{NetworkProxy, resolve_network_proxy};

use crate::{Asset, Error, MANIFEST_NAME, Manifest, REPO, SIG_SUFFIX};

/// Whole-request limit for the manifest and its signature.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// How long slower sources may still answer once one has, so a stale proxy
/// cache cannot hide a newer release and the download order reflects speed.
const GRACE: Duration = Duration::from_millis(1500);
const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_ASSET_BYTES: u64 = 512 * 1024 * 1024;

/// Build ordered mirror prefixes (`None` = direct origin, `Some(prefix)` = validated GitHub mirror).
pub fn default_mirrors(custom_proxy: &str) -> Vec<Option<String>> {
    let mut out = Vec::with_capacity(2 + BUILTIN_GITHUB_MIRRORS.len());
    if let Some(prefix) = normalize_mirror_prefix(custom_proxy) {
        out.push(Some(prefix));
    }
    out.push(None);
    for &(_, prefix) in BUILTIN_GITHUB_MIRRORS {
        if !out
            .iter()
            .any(|existing| existing.as_deref() == Some(prefix))
        {
            out.push(Some(prefix.to_owned()));
        }
    }
    out
}

/// Apply an optional mirror prefix (`None` = direct) to `url`.
pub fn mirror_url(mirror: Option<&str>, url: &str) -> String {
    match mirror {
        None => url.to_owned(),
        Some(prefix) => format!("{prefix}{url}"),
    }
}

/// Short display label for a mirror prefix (`"GitHub"` when direct).
pub fn mirror_label(mirror: Option<&str>) -> String {
    match mirror {
        None => "GitHub".into(),
        Some(prefix) => prefix
            .split("://")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .unwrap_or(prefix)
            .into(),
    }
}

pub struct Client {
    origin: String,
    public_key: String,
    check_http: Arc<HttpClient>,
    network_proxy: NetworkProxy,
}

/// A verified manifest and the mirror prefixes ordered for downloading: those
/// that answered fastest first, then the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub manifest: Manifest,
    pub mirrors: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub source: String,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    /// The client for github.com and the compiled-in release key.
    pub fn new() -> Self {
        Self::with("https://github.com".into(), crate::PUBLIC_KEY.into())
    }

    pub fn with(origin: String, public_key: String) -> Self {
        Self::with_proxy(origin, public_key, "")
    }

    pub fn with_proxy(origin: String, public_key: String, proxy: &str) -> Self {
        let proxy_inputs = [proxy];
        let network_proxy = resolve_network_proxy(&proxy_inputs);
        let check_http = Arc::new(HttpClient::new(HttpClientOptions {
            proxy: ProxySource::Resolve {
                inputs: vec![proxy.to_owned()],
                use_system_proxy: true,
            },
            timeout_global: Some(CHECK_TIMEOUT),
            http_status_as_error: true,
            ..Default::default()
        }));
        Self {
            origin: origin.trim_end_matches('/').into(),
            public_key,
            check_http,
            network_proxy,
        }
    }

    pub fn manifest_url(&self) -> String {
        format!(
            "{}/{REPO}/releases/latest/download/{MANIFEST_NAME}",
            self.origin
        )
    }

    pub fn asset_url(&self, manifest: &Manifest, asset: &Asset) -> String {
        format!(
            "{}/{REPO}/releases/download/{}/{}",
            self.origin, manifest.tag, asset.name
        )
    }

    /// Ask every source at once for the signed manifest. The newest verified
    /// manifest wins.
    pub fn check(&self, mirrors: &[Option<String>]) -> Result<Checked, Error> {
        if mirrors.is_empty() {
            return Err(Error::Unreachable("no sources".into()));
        }
        let (tx, rx) = crossbeam_channel::unbounded();
        let url = self.manifest_url();
        for (i, mirror) in mirrors.iter().enumerate() {
            let (tx, url, mirror) = (tx.clone(), url.clone(), mirror.clone());
            let (http, key) = (Arc::clone(&self.check_http), self.public_key.clone());
            let _ = std::thread::Builder::new()
                .name(format!("nanatype-update-check-{i}"))
                .spawn(move || {
                    let started = Instant::now();
                    let result = fetch_manifest(&http, &key, mirror.as_deref(), &url);
                    let _ = tx.send((i, result, started.elapsed()));
                });
        }
        drop(tx);
        let mut answered: Vec<(usize, Manifest, Duration)> = Vec::new();
        let mut failures: Vec<(usize, Error)> = Vec::new();
        let mut deadline = Instant::now() + CHECK_TIMEOUT + GRACE;
        while let Ok((i, result, took)) = rx.recv_deadline(deadline) {
            nanatype_diag::event!(
                crate::diag::SOURCE_CHECKED,
                source = i,
                ok = result.is_ok(),
                ms = took.as_millis() as u64,
            );
            if let Err(error) = &result {
                nanatype_diag::report!(crate::diag::SOURCE_FAILED, source = i; "{error}");
            }
            match result {
                Ok(manifest) => {
                    if answered.is_empty() {
                        deadline = deadline.min(Instant::now() + GRACE);
                    }
                    answered.push((i, manifest, took));
                }
                Err(e) => failures.push((i, e)),
            }
        }
        let manifest = answered
            .iter()
            .max_by(|a, b| version_order(&a.1, &b.1).then(b.2.cmp(&a.2)))
            .map(|(_, m, _)| m.clone())
            .ok_or_else(|| summarize(mirrors, &failures))?;
        answered.sort_by_key(|(_, _, took)| *took);
        let mut ordered: Vec<Option<String>> = answered
            .iter()
            .filter(|(_, m, _)| m.version == manifest.version)
            .map(|(i, _, _)| mirrors[*i].clone())
            .collect();
        for mirror in mirrors {
            if !ordered.contains(mirror) {
                ordered.push(mirror.clone());
            }
        }
        Ok(Checked {
            manifest,
            mirrors: ordered,
        })
    }

    /// Download `asset` into `dir`, trying `mirrors` in order using HTTP `Range`
    /// resumption via [`nanatype_net::mirror::probe_and_download`] until one delivers
    /// the published size and SHA-256 digest.
    pub fn download(
        &self,
        manifest: &Manifest,
        asset: &Asset,
        mirrors: &[Option<String>],
        dir: &Path,
        mut progress: impl FnMut(Progress),
        cancel: &AtomicBool,
    ) -> Result<PathBuf, Error> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        std::fs::create_dir_all(dir)?;
        let path = dir.join(&asset.name);
        let partial = dir.join(format!("{}.part", asset.name));
        let url = self.asset_url(manifest, asset);

        let mut candidates = Vec::with_capacity(mirrors.len() + 1);
        for mirror in mirrors {
            if mirror.is_none() && self.network_proxy.transport_proxy.is_some() {
                candidates.push(DownloadCandidate {
                    label: "Proxy -> GitHub".into(),
                    url: url.clone(),
                    via_proxy: true,
                });
            }
            candidates.push(DownloadCandidate {
                label: mirror_label(mirror.as_deref()),
                url: mirror_url(mirror.as_deref(), &url),
                via_proxy: false,
            });
        }

        let cancel_arc = Arc::new(AtomicBool::new(cancel.load(Ordering::Acquire)));
        let opts = ProbeDownloadOptions {
            proxy: &self.network_proxy,
            partial_path: &partial,
            estimated_bytes: asset.size,
            expected_size: Some(asset.size),
            expected_sha256: Some(&asset.sha256),
            max_bytes: MAX_ASSET_BYTES.max(asset.size),
            probe_fastest: false,
            probe_timeout: Duration::from_secs(5),
            connect_timeout: Duration::from_secs(10),
            recv_timeout: Duration::from_secs(120),
        };
        let done = AtomicBool::new(false);
        let res = std::thread::scope(|scope| {
            let done_ref = &done;
            let cancel_target = Arc::clone(&cancel_arc);
            scope.spawn(move || {
                while !done_ref.load(Ordering::Acquire) {
                    if cancel.load(Ordering::Acquire) {
                        cancel_target.store(true, Ordering::Release);
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            });
            let out = probe_and_download(candidates, &opts, Some(&cancel_arc), |p| {
                progress(Progress {
                    done: p.downloaded_bytes,
                    total: asset.size,
                    source: p.source_label.to_owned(),
                });
            });
            done.store(true, Ordering::Release);
            out
        });

        match res {
            Ok(()) => {
                nanatype_platform::fs::rename_atomic_part(&partial, &path)?;
                nanatype_diag::event!(crate::diag::DOWNLOADED, source = 0usize, bytes = asset.size);
                Ok(path)
            }
            Err(FetchError::Cancelled) => Err(Error::Cancelled),
            Err(FetchError::Io(msg)) => Err(Error::Io(msg)),
            Err(FetchError::Message(msg)) => {
                if cancel.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                nanatype_diag::report!(crate::diag::DOWNLOAD_FAILED, source = 0usize; "{msg}");
                Err(Error::Download(msg))
            }
        }
    }
}

/// Why no source answered: a rejected manifest outranks "no release",
/// which outranks network failures.
fn summarize(mirrors: &[Option<String>], failures: &[(usize, Error)]) -> Error {
    let detail = |pick: fn(&Error) -> bool| {
        failures
            .iter()
            .filter(|(_, e)| pick(e))
            .map(|(i, e)| format!("{}: {e}", mirror_label(mirrors[*i].as_deref())))
            .collect::<Vec<_>>()
            .join("; ")
    };
    if failures
        .iter()
        .any(|(_, e)| matches!(e, Error::BadManifest(_)))
    {
        Error::BadManifest(detail(|e| matches!(e, Error::BadManifest(_))))
    } else if failures.iter().any(|(_, e)| *e == Error::NoRelease) {
        Error::NoRelease
    } else {
        Error::Unreachable(detail(|_| true))
    }
}

fn fetch_manifest(
    http: &HttpClient,
    public_key: &str,
    mirror: Option<&str>,
    url: &str,
) -> Result<Manifest, Error> {
    let manifest = get_small(http, &mirror_url(mirror, url))?;
    let signature = get_small(http, &mirror_url(mirror, &format!("{url}{SIG_SUFFIX}")))?;
    crate::verify(&manifest, &signature, public_key)
}

fn get_small(http: &HttpClient, url: &str) -> Result<Vec<u8>, Error> {
    http.get_bytes_limited(
        url,
        MAX_MANIFEST_BYTES,
        &[],
        RedirectPolicy::Follow(5),
        UrlPolicy::Any,
    )
    .map_err(|e| match e {
        HttpError::Status { status: 404, .. } => Error::NoRelease,
        other => Error::Unreachable(other.to_string()),
    })
}

fn version_order(a: &Manifest, b: &Manifest) -> std::cmp::Ordering {
    let parse = |m: &Manifest| crate::version::parse(&m.version);
    parse(a).cmp(&parse(b))
}
