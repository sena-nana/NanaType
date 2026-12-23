//! A credential kept in the system secret store, loaded and persisted
//! asynchronously on a dedicated background worker so the UI thread never blocks
//! on DPAPI / Keychain I/O.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{Sender, unbounded};
use nanatype_diag::EventDescriptor;
use nanatype_platform::secrets::SecretStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretSlot {
    ObsPassword,
    BlivechatAuth,
    LaplaceToken,
}

impl SecretSlot {
    fn thread_name(self) -> &'static str {
        match self {
            Self::ObsPassword => "nanatype-secret-obs",
            Self::BlivechatAuth => "nanatype-secret-blivechat",
            Self::LaplaceToken => "nanatype-secret-laplace",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretOp {
    Save,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretEvent {
    Loaded {
        slot: SecretSlot,
        generation: u64,
        value: Option<String>,
    },
    WriteFailed {
        slot: SecretSlot,
        op: SecretOp,
        error: String,
    },
}

pub type SecretNotify = Arc<dyn Fn(SecretEvent) + Send + Sync>;

trait SecretBackend: Send + Sync {
    fn load(&self) -> std::io::Result<Option<Vec<u8>>>;
    fn save(&self, value: &[u8]) -> std::io::Result<()>;
    fn clear(&self) -> std::io::Result<()>;
}

struct PlatformBackend(SecretStore);

impl SecretBackend for PlatformBackend {
    fn load(&self) -> std::io::Result<Option<Vec<u8>>> {
        self.0.load()
    }

    fn save(&self, value: &[u8]) -> std::io::Result<()> {
        self.0.save(value)
    }

    fn clear(&self) -> std::io::Result<()> {
        self.0.clear()
    }
}

enum WorkerTask {
    Load { generation: u64 },
    Write { value: String },
}

pub struct LazySecret {
    dir: PathBuf,
    slot: SecretSlot,
    backend: Arc<dyn SecretBackend>,
    value: Option<Option<String>>,
    loading: bool,
    generation: u64,
    /// Reported with `op` 0 read / 1 save / 2 clear.
    failed: &'static EventDescriptor,
    /// Surrounding whitespace is not part of the value (a pasted code), as
    /// opposed to a password, where it may be.
    trim: bool,
    notify: SecretNotify,
    worker: Option<Sender<WorkerTask>>,
}

impl LazySecret {
    pub fn new(
        config_dir: &Path,
        name: &str,
        slot: SecretSlot,
        failed: &'static EventDescriptor,
        trim: bool,
        notify: impl Fn(SecretEvent) + Send + Sync + 'static,
    ) -> Self {
        Self::with_backend(
            config_dir,
            slot,
            Arc::new(PlatformBackend(SecretStore::new(config_dir, name))),
            failed,
            trim,
            Arc::new(notify),
        )
    }

    fn with_backend(
        config_dir: &Path,
        slot: SecretSlot,
        backend: Arc<dyn SecretBackend>,
        failed: &'static EventDescriptor,
        trim: bool,
        notify: SecretNotify,
    ) -> Self {
        Self {
            dir: config_dir.to_path_buf(),
            slot,
            backend,
            value: None,
            loading: false,
            generation: 0,
            failed,
            trim,
            notify,
            worker: None,
        }
    }

    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    fn clean<'a>(&self, value: &'a str) -> &'a str {
        if self.trim { value.trim() } else { value }
    }

    fn sender(&mut self) -> &Sender<WorkerTask> {
        let slot = self.slot;
        let backend = Arc::clone(&self.backend);
        let failed = self.failed;
        let trim = self.trim;
        let notify = Arc::clone(&self.notify);
        self.worker.get_or_insert_with(|| {
            let (tx, rx) = unbounded::<WorkerTask>();
            let _ = thread::Builder::new()
                .name(slot.thread_name().into())
                .spawn(move || {
                    for task in rx {
                        match task {
                            WorkerTask::Load { generation } => {
                                let value = match backend.load() {
                                    Ok(bytes) => {
                                        bytes.and_then(|b| String::from_utf8(b).ok()).filter(|v| {
                                            let cleaned = if trim { v.trim() } else { v.as_str() };
                                            !cleaned.is_empty()
                                        })
                                    }
                                    Err(e) => {
                                        nanatype_diag::report!(*failed, op = 0u64; "{e}");
                                        None
                                    }
                                };
                                notify(SecretEvent::Loaded {
                                    slot,
                                    generation,
                                    value,
                                });
                            }
                            WorkerTask::Write { value } => {
                                if value.is_empty() {
                                    if let Err(e) = backend.clear() {
                                        nanatype_diag::report!(*failed, op = 2u64; "{e}");
                                        notify(SecretEvent::WriteFailed {
                                            slot,
                                            op: SecretOp::Clear,
                                            error: e.to_string(),
                                        });
                                    }
                                } else if let Err(e) = backend.save(value.as_bytes()) {
                                    nanatype_diag::report!(*failed, op = 1u64; "{e}");
                                    notify(SecretEvent::WriteFailed {
                                        slot,
                                        op: SecretOp::Save,
                                        error: e.to_string(),
                                    });
                                }
                            }
                        }
                    }
                });
            tx
        })
    }

    /// Return the resolved cached secret (`Some(value)`), or `None` if an
    /// asynchronous load is now in flight on the background worker.
    pub fn ensure_loaded(&mut self) -> Option<Option<String>> {
        if let Some(cached) = &self.value {
            return Some(cached.clone());
        }
        if !self.loading {
            self.loading = true;
            let generation = self.generation;
            let _ = self.sender().send(WorkerTask::Load { generation });
        }
        None
    }

    /// Apply a completed background load if its `generation` is still current.
    /// Returns `true` when the cached state transitioned from unresolved/stale.
    pub fn apply_loaded(&mut self, generation: u64, value: Option<String>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        self.value = Some(value);
        true
    }

    /// A value is known for this run, without reading the store for it.
    pub fn held(&self) -> bool {
        self.value.as_ref().is_some_and(Option::is_some)
    }

    /// Update the in-memory secret immediately and persist or clear on the
    /// background worker.
    pub fn set_async(&mut self, value: &str) {
        let value = self.clean(value).to_owned();
        self.value = Some((!value.is_empty()).then(|| value.clone()));
        self.loading = false;
        self.generation = self.generation.wrapping_add(1);
        let _ = self.sender().send(WorkerTask::Write { value });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum MockOp {
        Load,
        Save(Vec<u8>),
        Clear,
    }

    struct MockBackend {
        stored: Mutex<Option<Vec<u8>>>,
        fail_writes: Mutex<bool>,
        gate: Mutex<(bool, bool)>,
        wake: Condvar,
        ops_wake: Condvar,
        block_loads: bool,
        ops: Mutex<Vec<MockOp>>,
    }

    impl MockBackend {
        fn new(initial: Option<&[u8]>, block_loads: bool) -> Arc<Self> {
            Arc::new(Self {
                stored: Mutex::new(initial.map(|b| b.to_vec())),
                fail_writes: Mutex::new(false),
                gate: Mutex::new((false, !block_loads)),
                wake: Condvar::new(),
                ops_wake: Condvar::new(),
                block_loads,
                ops: Mutex::new(Vec::new()),
            })
        }

        fn wait_ops(&self, count: usize) {
            let mut ops = self.ops.lock().unwrap();
            while ops.len() < count {
                ops = self.ops_wake.wait(ops).unwrap();
            }
        }

        fn wait_load_entered(&self) {
            let mut g = self.gate.lock().unwrap();
            while !g.0 {
                g = self.wake.wait(g).unwrap();
            }
        }

        fn release_load(&self) {
            self.gate.lock().unwrap().1 = true;
            self.wake.notify_all();
        }
    }

    impl SecretBackend for MockBackend {
        fn load(&self) -> std::io::Result<Option<Vec<u8>>> {
            self.ops.lock().unwrap().push(MockOp::Load);
            self.ops_wake.notify_all();
            if self.block_loads {
                let mut g = self.gate.lock().unwrap();
                g.0 = true;
                self.wake.notify_all();
                while !g.1 {
                    g = self.wake.wait(g).unwrap();
                }
            }
            Ok(self.stored.lock().unwrap().clone())
        }

        fn save(&self, value: &[u8]) -> std::io::Result<()> {
            // Settled before the op is announced: `wait_ops` lets the test flip it.
            let fail = *self.fail_writes.lock().unwrap();
            self.ops.lock().unwrap().push(MockOp::Save(value.to_vec()));
            self.ops_wake.notify_all();
            if fail {
                return Err(std::io::Error::other("write denied"));
            }
            *self.stored.lock().unwrap() = Some(value.to_vec());
            Ok(())
        }

        fn clear(&self) -> std::io::Result<()> {
            // Settled before the op is announced: `wait_ops` lets the test flip it.
            let fail = *self.fail_writes.lock().unwrap();
            self.ops.lock().unwrap().push(MockOp::Clear);
            self.ops_wake.notify_all();
            if fail {
                return Err(std::io::Error::other("clear denied"));
            }
            *self.stored.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn ensure_loaded_never_blocks_ui_thread_and_caches_background_result() {
        let backend = MockBackend::new(Some(b"  secret-pw  "), true);
        let (tx, rx) = unbounded();
        let mut secret = LazySecret::with_backend(
            Path::new("."),
            SecretSlot::BlivechatAuth,
            backend.clone(),
            &crate::diag::BLIVECHAT_SECRET_FAILED,
            true,
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );

        let started = Instant::now();
        assert_eq!(secret.ensure_loaded(), None);
        assert!(started.elapsed() < Duration::from_millis(50));
        // Repeated poll while loading does not queue duplicate loads.
        assert_eq!(secret.ensure_loaded(), None);
        backend.wait_load_entered();
        backend.release_load();

        let SecretEvent::Loaded {
            slot,
            generation,
            value,
        } = rx.recv_timeout(Duration::from_secs(2)).unwrap()
        else {
            panic!("expected loaded event");
        };
        assert_eq!(slot, SecretSlot::BlivechatAuth);
        assert!(secret.apply_loaded(generation, value));
        assert!(secret.held());
        assert_eq!(
            secret.ensure_loaded(),
            Some(Some("  secret-pw  ".to_owned()))
        );
        assert_eq!(backend.ops.lock().unwrap().len(), 1);
    }

    #[test]
    fn set_async_bumps_generation_so_stale_load_does_not_overwrite_newer_value() {
        let backend = MockBackend::new(Some(b"stale-token"), true);
        let (tx, rx) = unbounded();
        let mut secret = LazySecret::with_backend(
            Path::new("."),
            SecretSlot::ObsPassword,
            backend.clone(),
            &crate::diag::OBS_SECRET_FAILED,
            false,
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );

        assert_eq!(secret.ensure_loaded(), None);
        backend.wait_load_entered();

        secret.set_async("fresh-token");
        assert!(secret.held());
        assert_eq!(secret.ensure_loaded(), Some(Some("fresh-token".to_owned())));

        backend.release_load();
        let SecretEvent::Loaded {
            generation, value, ..
        } = rx.recv_timeout(Duration::from_secs(2)).unwrap()
        else {
            panic!("expected stale load event");
        };
        assert!(!secret.apply_loaded(generation, value));
        assert_eq!(secret.ensure_loaded(), Some(Some("fresh-token".to_owned())));
    }

    #[test]
    fn set_async_serializes_save_clear_and_reports_failures() {
        let backend = MockBackend::new(None, false);
        let (tx, rx) = unbounded();
        let mut secret = LazySecret::with_backend(
            Path::new("."),
            SecretSlot::LaplaceToken,
            backend.clone(),
            &crate::diag::LAPLACE_SECRET_FAILED,
            true,
            Arc::new(move |ev| {
                let _ = tx.send(ev);
            }),
        );

        secret.set_async("  tok1  ");
        assert!(secret.held());
        secret.set_async("   ");
        assert!(!secret.held());
        backend.wait_ops(2);
        *backend.fail_writes.lock().unwrap() = true;
        secret.set_async("tok2");

        let fail = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            fail,
            SecretEvent::WriteFailed {
                slot: SecretSlot::LaplaceToken,
                op: SecretOp::Save,
                error: "write denied".to_owned(),
            }
        );
        let ops = backend.ops.lock().unwrap();
        assert_eq!(ops.len(), 3);
        assert_eq!(ops[0], MockOp::Save(b"tok1".to_vec()));
        assert_eq!(ops[1], MockOp::Clear);
        assert_eq!(ops[2], MockOp::Save(b"tok2".to_vec()));
    }
}
