//! Update checks and downloads off the UI thread (`nanatype_update`).

use nanatype_update::{Asset, Checked, Client, Error, Kind, Progress, Target, default_mirrors};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug)]
pub enum Event {
    Checked {
        manual: bool,
        result: Result<Checked, Error>,
    },
    Progress(Progress),
    Downloaded(Result<PathBuf, Error>),
}

pub struct Updater {
    dir: PathBuf,
    post: Arc<dyn Fn(Event) + Send + Sync>,
    /// The running download's stop flag.
    cancel: Mutex<Arc<AtomicBool>>,
    proxy: Mutex<String>,
}

impl Updater {
    /// Clean up only incomplete `.part` downloads from earlier runs so verified
    /// packages remain cached for retry or inspection.
    pub fn new(dir: PathBuf, post: impl Fn(Event) + Send + Sync + 'static) -> Self {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("part") {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        Self {
            dir,
            post: Arc::new(post),
            cancel: Mutex::default(),
            proxy: Mutex::default(),
        }
    }

    /// Check after `delay` (startup checks wait for the app to settle),
    /// through `proxy`, the app's one proxy setting.
    pub fn check(&self, proxy: &str, delay: Duration, manual: bool) {
        let proxy = proxy.trim().to_owned();
        *self.proxy.lock().unwrap_or_else(|e| e.into_inner()) = proxy.clone();
        // A user's own proxy/mirror first, then GitHub and the built-in ones at once.
        let sources = default_mirrors(&proxy);
        let post = self.post.clone();
        let _ = std::thread::Builder::new()
            .name("nanatype-update-check".into())
            .spawn(move || {
                std::thread::sleep(delay);
                let result = Client::with_proxy(
                    "https://github.com".into(),
                    nanatype_update::PUBLIC_KEY.into(),
                    &proxy,
                )
                .check(&sources);
                post(Event::Checked { manual, result });
            });
    }

    /// Download `asset`, stopping any earlier download.
    pub fn download(&self, checked: &Checked, asset: &Asset, proxy: &str) {
        let cancel = Arc::new(AtomicBool::new(false));
        let previous = std::mem::replace(&mut *self.lock(), cancel.clone());
        previous.store(true, Ordering::Relaxed);
        let (checked, asset, dir) = (checked.clone(), asset.clone(), self.dir.clone());
        let proxy = proxy.trim().to_owned();
        *self.proxy.lock().unwrap_or_else(|e| e.into_inner()) = proxy.clone();
        let mut mirrors = default_mirrors(&proxy);
        for m in &checked.mirrors {
            if !mirrors.contains(m) {
                mirrors.push(m.clone());
            }
        }
        let post = self.post.clone();
        let _ = std::thread::Builder::new()
            .name("nanatype-update-download".into())
            .spawn(move || {
                let result = Client::with_proxy(
                    "https://github.com".into(),
                    nanatype_update::PUBLIC_KEY.into(),
                    &proxy,
                )
                .download(
                    &checked.manifest,
                    &asset,
                    &mirrors,
                    &dir,
                    |p| post(Event::Progress(p)),
                    &cancel,
                );
                post(Event::Downloaded(result));
            });
    }

    pub fn cancel(&self) {
        self.lock().store(true, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Arc<AtomicBool>> {
        self.cancel.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The download for this installation, if the release has one.
pub fn pick(checked: &Checked) -> Option<Asset> {
    let target = Target::current()?;
    let kinds: &[Kind] = match target {
        Target::WindowsX86_64 if installed() => &[Kind::Installer],
        Target::WindowsX86_64 => &[Kind::Portable],
        _ => &[Kind::Dmg, Kind::AppZip],
    };
    checked.manifest.select(target, kinds).cloned()
}

/// Whether this copy came from the installer: Inno Setup leaves its
/// uninstaller beside the program.
fn installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("unins000.exe").is_file()))
        .unwrap_or(false)
}

/// Hand a verified download to the system. Returns whether the app should
/// quit so the installer can replace its files.
pub fn install(path: &Path, kind: Kind) -> std::io::Result<bool> {
    match kind {
        Kind::Installer => {
            crate::shell::launch_installer(path)?;
            Ok(true)
        }
        Kind::Dmg => {
            #[cfg(target_os = "macos")]
            std::process::Command::new("open").arg(path).spawn()?;
            Ok(false)
        }
        _ => {
            if let Some(dir) = path.parent() {
                crate::shell::reveal(dir);
            }
            Ok(false)
        }
    }
}
