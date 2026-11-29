//! Serialized background transaction queue, directory sync state machine,
//! and background worker tasks (validation, recovery, asset preview, export).
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use nanatype_frame::plugin_host::background;
use nanatype_theme::{PackageProject, SkinRegistry};

use crate::msg::Msg;
use crate::session::{self as pe, Action};
use crate::ui::DataTarget;

use super::App;

/// Explicit open-request cancellation gate replacing raw `opening += 1` side-effects.
#[derive(Default)]
pub struct OpenGate {
    ticket: u64,
}

impl OpenGate {
    pub fn begin(&mut self) -> u64 {
        self.ticket += 1;
        self.ticket
    }

    pub fn cancel(&mut self) {
        self.ticket += 1;
    }

    pub fn is_current(&self, ticket: u64) -> bool {
        ticket == self.ticket
    }
}

/// Coordinates directory watch scans and saves without overlapping boolean flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirectorySync {
    #[default]
    Idle,
    Scanning {
        rescan: bool,
    },
    Saving {
        rescan: bool,
    },
}

impl DirectorySync {
    pub fn reset(&mut self) {
        *self = Self::Idle;
    }

    /// Ask to start a scan. Returns `true` when the caller should spawn the scan
    /// immediately; otherwise records `rescan = true` on the active state.
    pub fn request_scan(&mut self) -> bool {
        match self {
            Self::Idle => {
                *self = Self::Scanning { rescan: false };
                true
            }
            Self::Scanning { rescan } | Self::Saving { rescan } => {
                *rescan = true;
                false
            }
        }
    }

    pub fn start_save(&mut self) {
        let rescan = matches!(self, Self::Scanning { .. } | Self::Saving { rescan: true });
        *self = Self::Saving { rescan };
    }

    /// Complete an in-flight scan. Returns `true` if another scan should be
    /// started immediately (unless a save is now active).
    pub fn finish_scan(&mut self, needs_retry: bool) -> bool {
        match self {
            Self::Saving { rescan } => {
                *rescan |= needs_retry;
                false
            }
            Self::Scanning { rescan } => {
                let retry = *rescan || needs_retry;
                *self = Self::Idle;
                retry
            }
            Self::Idle => needs_retry,
        }
    }

    pub fn finish_save(&mut self) -> bool {
        let rescan = matches!(self, Self::Saving { rescan: true });
        *self = Self::Idle;
        rescan
    }
}

/// Mutation closure executed inside a serialized editor transaction.
pub type ApplyEdit =
    Box<dyn FnOnce(&mut PackageProject, &SkinRegistry) -> Result<(), String> + Send + 'static>;

pub struct EditTx {
    pub name: &'static str,
    pub prefix: String,
    pub rename: Option<(DataTarget, DataTarget)>,
    pub refresh_asset: bool,
    pub apply: ApplyEdit,
}

pub enum TxOp {
    Edit(EditTx),
    Save,
}

/// FIFO-serialized transaction queue guaranteeing `Save` waits for all queued
/// edits and aborts if a preceding edit in the batch fails.
#[derive(Default)]
pub struct TransactionQueue {
    pending: VecDeque<(u64, TxOp)>,
    in_flight: Option<u64>,
    next_tx_id: u64,
    edit_failed: bool,
}

impl TransactionQueue {
    pub fn enqueue_edit(&mut self, session_id: u64, op: EditTx) {
        self.pending.push_back((session_id, TxOp::Edit(op)));
    }

    pub fn enqueue_save(&mut self, session_id: u64) {
        if !matches!(self.pending.back(), Some((id, TxOp::Save)) if *id == session_id) {
            self.pending.push_back((session_id, TxOp::Save));
        }
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.in_flight = None;
        self.edit_failed = false;
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some() || !self.pending.is_empty()
    }

    pub fn finish_edit(&mut self, tx_id: u64, ok: bool) -> bool {
        if self.in_flight != Some(tx_id) {
            return false;
        }
        self.in_flight = None;
        if !ok {
            self.edit_failed = true;
        }
        true
    }

    pub fn finish_save(&mut self) {
        self.in_flight = None;
    }

    fn next_id(&mut self) -> u64 {
        self.next_tx_id += 1;
        self.next_tx_id
    }
}

pub fn inspect_strict(registry: &SkinRegistry, project: &PackageProject) -> Result<(), String> {
    registry.inspect_project(project).map(|_| ()).map_err(|e| {
        e.iter()
            .map(|e| format!("{}: {}", e.field, e.message))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

pub fn pump(app: &mut App) {
    while app.tx_queue.in_flight.is_none() {
        let Some((session_id, op)) = app.tx_queue.pending.pop_front() else {
            app.tx_queue.edit_failed = false;
            break;
        };
        let Some(s) = app.package_editor.session.as_mut() else {
            app.tx_queue.clear();
            break;
        };
        if s.id != session_id {
            continue;
        }
        match op {
            TxOp::Edit(edit) => {
                let tx_id = app.tx_queue.next_id();
                app.tx_queue.in_flight = Some(tx_id);
                let mut project = s.project.clone();
                let registry = app.registry.clone();
                let (name, prefix, rename, refresh_asset, apply) = (
                    edit.name,
                    edit.prefix,
                    edit.rename,
                    edit.refresh_asset,
                    edit.apply,
                );
                background(name, &app.ctx, move || {
                    let result = apply(&mut project, &registry).map(|()| project);
                    Msg::PackageEditor(Action::TxFinished {
                        session: session_id,
                        tx_id,
                        prefix,
                        rename,
                        refresh_asset,
                        result,
                    })
                });
                break;
            }
            TxOp::Save => {
                if app.tx_queue.edit_failed {
                    app.pending = None;
                    s.cancel_close();
                    continue;
                }
                if s.saving {
                    continue;
                }
                if let Err(e) = s.ensure_forms_applied() {
                    app.pending = None;
                    s.cancel_close();
                    app.notice(e, true);
                    continue;
                }
                s.saving = true;
                app.dir_sync.start_save();
                let tx_id = app.tx_queue.next_id();
                app.tx_queue.in_flight = Some(tx_id);
                let (project, mut info) = (s.project.clone(), s.info.clone());
                info.saved_at = pe::now_s();
                if let Ok(m) = project.manifest() {
                    info.package = m.meta.id;
                }
                let dir = app.package_editor.drafts.clone();
                let baseline = s.disk_baseline().clone();
                let target = s.directory().map(PathBuf::from);
                let (installed, data) = (app.paths.packages(), app.paths.data.clone());
                background("editor-save", &app.ctx, move || {
                    let result = if let Some(root) = target {
                        crate::directory::save(&root, &installed, &data, &baseline, &project)
                    } else {
                        nanatype_theme::editor::save_draft(&dir, &info, &project)
                            .map_err(|e| e.to_string())
                    };
                    Msg::PackageEditor(Action::SaveFinished {
                        session: session_id,
                        info,
                        project,
                        result,
                    })
                });
                app.editor_publish();
                break;
            }
        }
    }
}

pub fn list_packages(app: &mut App) {
    app.listing += 1;
    let (ticket, registry) = (app.listing, app.registry.clone());
    background("package-list", &app.ctx, move || Msg::PackagesListed {
        ticket,
        rows: Arc::new(nanatype_frame::packages::package_rows(&registry)),
    });
}

pub fn load_key(app: &mut App, create: bool) {
    if app.key_loading {
        return;
    }
    app.key_loading = true;
    let keys = app.package_editor.keys.clone();
    background("editor-key", &app.ctx, move || {
        Msg::PackageEditor(Action::KeyLoaded((|| {
            let key = keys.load()?;
            if key.is_some() || !create {
                return Ok(key);
            }
            let key = nanatype_theme::SealIdentity::generate().map_err(|e| e.to_string())?;
            keys.save(&key)?;
            Ok(Some(key))
        })()))
    });
}

pub fn open_session(
    app: &mut App,
    open: impl FnOnce() -> Result<pe::Session, String> + Send + 'static,
) {
    let ticket = app.open_gate.begin();
    background("package-editor-open", &app.ctx, move || {
        Msg::PackageEditor(Action::OpenFinished {
            ticket,
            result: open().map(Box::new),
        })
    });
}

pub fn export_project(app: &mut App, path: PathBuf) {
    let Some(session) = &app.package_editor.session else {
        return;
    };
    if let Err(e) = session.ensure_forms_applied() {
        app.notice(e, true);
        return;
    }
    let project = session.project.clone();
    let registry = app.registry.clone();
    background("package-editor-export", &app.ctx, move || {
        Msg::PackageEditor(Action::Exported((|| {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let report = pe::validate_with_worker(&registry, &project, &exe);
            if report.errors() > 0 {
                return Err(report
                    .diagnostics
                    .iter()
                    .filter(|d| d.level == nanatype_theme::editor::Level::Error)
                    .map(|d| format!("{}:{}: {}", d.path, d.line, d.message))
                    .collect::<Vec<_>>()
                    .join("\n"));
            }
            pe::export(&registry, &project, &path)
        })()))
    });
}

pub fn prepare_current_asset(app: &mut App) {
    if let Some(path) = app
        .package_editor
        .session
        .as_ref()
        .and_then(|s| s.selected_path().map(str::to_owned))
    {
        prepare_asset(app, &path);
    }
}

pub fn prepare_asset(app: &mut App, path: &str) {
    app.ui.proj().asset.set(None);
    if let Some(audio) = app.audio.take() {
        audio.stop();
    }
    let Some(s) = &app.package_editor.session else {
        return;
    };
    let Some(bytes) = s.project.files.get(path) else {
        return;
    };
    let (kind, _) = nanatype_theme::editor::describe(path, bytes);
    if !matches!(
        kind,
        nanatype_theme::editor::AssetKind::Image
            | nanatype_theme::editor::AssetKind::Font
            | nanatype_theme::editor::AssetKind::Audio
    ) {
        return;
    }
    let (session, version, path, bytes) = (s.id, s.version, path.to_owned(), bytes.clone());
    background("editor-asset-preview", &app.ctx, move || {
        let result = crate::asset::prepare(&path, bytes).map(Arc::new);
        Msg::PackageEditor(Action::AssetPrepared {
            session,
            version,
            path,
            result,
        })
    });
}

pub fn poll_directory(app: &mut App, id: u64) {
    let Some(s) = &app.package_editor.session else {
        return;
    };
    if s.id != id {
        return;
    }
    let Some(root) = s.directory().map(PathBuf::from) else {
        return;
    };
    if s.saving || !app.dir_sync.request_scan() {
        return;
    }
    let (session, version, installed) = (s.id, s.version, app.paths.packages());
    background("editor-directory-scan", &app.ctx, move || {
        Msg::PackageEditor(Action::DirectoryScanned {
            session,
            version,
            result: crate::directory::read(&root, &installed),
        })
    });
}

pub fn list_recoveries(app: &App) {
    let root = app.package_editor.drafts.clone();
    background("editor-recoveries", &app.ctx, move || {
        Msg::PackageEditor(Action::Recoveries(crate::recovery::list(&root)))
    });
}

pub fn remove_recovery(app: &App, id: String) {
    let root = app.package_editor.drafts.clone();
    background("editor-discard-recovery", &app.ctx, move || {
        let _ = crate::recovery::remove(&root, &id);
        Msg::PackageEditor(Action::Recoveries(crate::recovery::list(&root)))
    });
}

pub fn list_drafts(app: &App) {
    let dir = app.package_editor.drafts.clone();
    background("package-drafts", &app.ctx, move || {
        Msg::PackageEditor(Action::Drafts(nanatype_theme::editor::list_drafts(&dir)))
    });
}

pub fn write_recovery(app: &mut App) {
    let Some(s) = &mut app.package_editor.session else {
        return;
    };
    s.recovering = true;
    let (session, version, epoch, snapshot, root) = (
        s.id,
        s.version,
        s.recovery_token(),
        s.recovery(),
        app.package_editor.drafts.clone(),
    );
    background("editor-recovery", &app.ctx, move || {
        Msg::PackageEditor(Action::RecoveryWritten {
            session,
            version,
            result: crate::recovery::write(&root, snapshot, &epoch, version),
        })
    });
}

pub fn run_validation(app: &App, ticket: u64, project: PackageProject) {
    let registry = app.registry.clone();
    background("package-editor-check", &app.ctx, move || {
        Msg::PackageEditor(Action::Validated {
            ticket,
            report: Arc::new(match std::env::current_exe() {
                Ok(exe) => pe::validate_with_worker(&registry, &project, &exe),
                Err(_) => pe::validate(&registry, &project),
            }),
        })
    });
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWake(std::thread::Thread);
    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut fut = std::pin::pin!(fut);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(out) => return out,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn offscreen_gpu() -> Result<nana_ui::GpuContext, String> {
    use nana_ui::wgpu;
    static GPU: std::sync::OnceLock<Result<nana_ui::GpuContext, String>> =
        std::sync::OnceLock::new();
    GPU.get_or_init(|| {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or_default(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| e.to_string())?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("nanatype-editor cover"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .map_err(|e| e.to_string())?;
        Ok(nana_ui::GpuContext::from_wgpu(adapter, device, queue))
    })
    .clone()
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb_u8(c: f32) -> u8 {
    let clamped = c.clamp(0.0, 1.0);
    let srgb = if clamped <= 0.003_130_8 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Snapshot the skin preview stage offscreen as straight-alpha sRGB PNG bytes.
#[allow(clippy::too_many_arguments)]
pub fn capture_cover_png(
    skin: Arc<nanatype_theme::Skin>,
    files: Arc<dyn nanatype_theme::SkinFiles>,
    urls: Arc<std::collections::HashMap<String, String>>,
    draft: nanatype_frame::ui::preview::Draft,
    settings: Arc<nanatype_settings::Settings>,
    theme: Arc<nana_ui::CompiledTheme>,
    locale: nanatype_i18n::Locale,
    chrome_dark: bool,
    speaker: String,
) -> Result<Vec<u8>, String> {
    use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
    use nana_ui::wgpu;
    use nana_ui::{
        GpuTextureDescriptor, GpuTextureFormat, GpuTextureUsages, NanaTextShaper,
        ScenePaintViewport, SceneWgpuPainter,
    };
    use nana_ui::runtime::{DocumentId, LayoutViewport, RuntimeDocument};
    use nanatype_frame::ui::{Stage, preview};

    let stage = Stage::new(settings, skin.clone(), locale);
    stage.chrome_dark.set(chrome_dark);
    stage.preview_name.set(speaker);
    stage.shader_preview.set(false);
    stage.reduced_motion.set(true);

    let assets = preview::StageAssets::prepare(
        (*skin).clone(),
        move |p| files.read(p).ok(),
        locale.tag(),
    );
    assets.pick_family(&draft.display.font);
    let (view, [logical_w, logical_h]) = preview::sample(
        stage,
        &assets.base,
        &assets.base.meta.id,
        &draft,
        preview::Surface::Display,
        urls,
    )
    .ok_or_else(|| "cannot build skin preview".to_owned())?;

    let width = (logical_w.ceil() as u32).clamp(64, 2048);
    let height = (logical_h.ceil() as u32).clamp(64, 2048);

    let doc_id = DocumentId::new(9_001).ok_or("invalid document id")?;
    let mut doc = RuntimeDocument::new(doc_id);
    let _ = doc.context_mut().set_theme_tokens(theme);
    nanatype_frame::apply_locale(doc.context_mut(), locale);
    doc.context_mut()
        .mount_view_root(doc_id, move || view)
        .map_err(|e| e.to_string())?;
    let mut shaper = NanaTextShaper::default();
    doc.flush(LayoutViewport::new(width as f32, height as f32), &mut shaper)
        .map_err(|e| e.to_string())?;

    let gpu = offscreen_gpu()?;
    let format = GpuTextureFormat::BGRA8_UNORM_SRGB;
    let mut painter = SceneWgpuPainter::new(&gpu, format);
    let (wake, image_ready) = std::sync::mpsc::sync_channel(1);
    painter.set_image_waker(Arc::new(move || {
        let _ = wake.try_send(());
    }));

    let texture = gpu
        .create_texture(&GpuTextureDescriptor {
            label: Some("nanatype-editor cover"),
            width,
            height,
            format,
            usage: GpuTextureUsages::RENDER_TARGET | GpuTextureUsages::COPY_SRC,
        })
        .map_err(|e| e.to_string())?;
    let target = texture.render_target().map_err(|e| e.to_string())?;
    let renderers = nanatype_frame::ui::sweep::renderers();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);

    loop {
        let rev = painter.image_revision();
        let mut frame = gpu.begin_frame("nanatype-editor cover");
        let viewport = ScenePaintViewport {
            logical_size: [width as f32, height as f32],
            physical_size: [width, height],
            scale_factor: 1.0,
            scene_origin: [0.0, 0.0],
            target_origin: [0.0, 0.0],
            clear_color: [0.0, 0.0, 0.0, 0.0],
            clear: true,
        };
        painter
            .paint(doc.scene(), &mut frame, &target, viewport, None, Some(&renderers))
            .map_err(|e| format!("{e:?}"))?;
        let submission = frame.submit();
        gpu.wgpu()
            .device()
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission.wgpu_index().clone()),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .map_err(|e| format!("cover GPU poll failed: {e:?}"))?;
        if rev != painter.image_revision() {
            continue;
        }
        if !painter.has_pending_images() || std::time::Instant::now() >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let _ = image_ready.recv_timeout(remaining);
    }

    let unpadded = (width as usize) * 4;
    let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
    let padded = unpadded.div_ceil(alignment) * alignment;
    let buffer_size = (padded * height as usize) as u64;
    let device = gpu.wgpu().device();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("nanatype-editor cover readback"),
        size: buffer_size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut frame = gpu.begin_frame("nanatype-editor cover readback");
    frame.wgpu_encoder().copy_texture_to_buffer(
        texture.wgpu().as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = frame.submit();
    let slice = buffer.slice(..);
    let (map_tx, map_rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = map_tx.send(res);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission.wgpu_index().clone()),
            timeout: Some(std::time::Duration::from_secs(10)),
        })
        .map_err(|e| format!("cover readback poll failed: {e:?}"))?;
    map_rx
        .recv_timeout(std::time::Duration::from_secs(10))
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("cover readback map failed: {e:?}"))?;

    let mapped = slice.get_mapped_range().map_err(|e| e.to_string())?;
    let mut pixels = Vec::with_capacity(unpadded * height as usize);
    for row in mapped.chunks_exact(padded) {
        for bgra in row[..unpadded].chunks_exact(4) {
            let a = bgra[3];
            if a == 0 {
                pixels.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let alpha = f32::from(a) / 255.0;
                let r = linear_to_srgb_u8(srgb_to_linear(f32::from(bgra[2]) / 255.0) / alpha);
                let g = linear_to_srgb_u8(srgb_to_linear(f32::from(bgra[1]) / 255.0) / alpha);
                let b = linear_to_srgb_u8(srgb_to_linear(f32::from(bgra[0]) / 255.0) / alpha);
                pixels.extend_from_slice(&[r, g, b, a]);
            }
        }
    }
    drop(mapped);
    buffer.unmap();

    let mut png = Vec::new();
    PngEncoder::new(&mut png)
        .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(png)
}
