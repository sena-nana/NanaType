//! Fetching Off World Live's OBS Spout2 plugin installer and starting it.
//!
//! The installer is pinned by size and SHA-256, so the GitHub file proxies
//! tried after github.com need not be trusted. Bump all four constants
//! together from the release at
//! <https://github.com/Off-World-Live/obs-spout2-plugin/releases>.

use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VERSION: &str = "1.15.0";
const NAME: &str = "OBS_Spout2_Plugin_Install_v1.15.0.exe";
const SIZE: u64 = 405_904;
const SHA256: &str = "b49480a6c1f0c41eb1881ba21a4356961b4ee8b75394a0793c6005285b2ee8c6";

const TIMEOUT: Duration = Duration::from_secs(60);

/// What the OBS steps show beside the plugin step.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Downloading {
        done: u64,
        total: u64,
    },
    /// The installer was started (it asks for administrator rights itself).
    Launched,
    Failed(String),
}

#[derive(Debug)]
pub enum Event {
    Progress { done: u64, total: u64 },
    Done(Result<PathBuf, String>),
}

fn url() -> String {
    format!(
        "https://github.com/Off-World-Live/obs-spout2-plugin/releases/download/{VERSION}/{NAME}"
    )
}

/// Download the installer into `dir` off the UI thread, trying the user's
/// own proxy (`proxy`, may be empty), github.com, then the built-in proxies.
/// A copy already there with the right digest is reused.
pub fn download(dir: PathBuf, proxy: &str, post: impl Fn(Event) + Send + 'static) {
    let proxy = proxy.trim().to_owned();
    let _ = std::thread::Builder::new()
        .name("nanatype-spout-plugin-download".into())
        .spawn(move || {
            let result = download_blocking(&dir, &proxy, |done, total| {
                post(Event::Progress { done, total });
            });
            post(Event::Done(result));
        });
}

fn download_blocking(
    dir: &Path,
    proxy: &str,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let dest = dir.join(NAME);
    if nanatype_net::mirror::verify_file_sha256(&dest, SHA256, Some(SIZE)) {
        return Ok(dest);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("create download dir: {e}"))?;
    let network_proxy = nanatype_net::proxy::resolve_network_proxy(&[proxy]);
    let candidates = nanatype_net::mirror::build_github_candidates(&url(), &network_proxy);
    let partial = dir.join(format!("{NAME}.part"));
    let opts = nanatype_net::mirror::ProbeDownloadOptions {
        proxy: &network_proxy,
        partial_path: &partial,
        estimated_bytes: SIZE,
        expected_size: Some(SIZE),
        expected_sha256: Some(SHA256),
        max_bytes: SIZE,
        probe_fastest: false,
        probe_timeout: Duration::from_secs(5),
        connect_timeout: Duration::from_secs(10),
        recv_timeout: TIMEOUT,
    };
    nanatype_net::mirror::probe_and_download(candidates, &opts, None, |p| {
        on_progress(p.downloaded_bytes, SIZE);
    })
    .map_err(|e| e.to_string())?;
    nanatype_platform::fs::rename_atomic_part(&partial, &dest).map_err(|e| e.to_string())?;
    Ok(dest)
}

/// Start the verified installer. It asks for administrator rights, which a
/// plain process spawn cannot grant, so it goes through the shell (UAC).
pub fn launch(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::shell::launch_installer(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::Interrupted {
                "uac-cancelled".into()
            } else {
                e.to_string()
            }
        })
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("the Spout2 plugin is for Windows only".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_digest_is_lowercase_hex() {
        assert_eq!(SHA256.len(), 64);
        assert!(
            SHA256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert!(NAME.contains(VERSION));
    }

    #[test]
    fn reuses_a_verified_copy_and_rejects_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NAME);
        std::fs::write(&path, vec![0u8; SIZE as usize]).unwrap();
        assert!(!nanatype_net::mirror::verify_file_sha256(
            &path,
            SHA256,
            Some(SIZE)
        ));
        std::fs::write(&path, b"short").unwrap();
        assert!(!nanatype_net::mirror::verify_file_sha256(
            &path,
            SHA256,
            Some(SIZE)
        ));
    }
}
