use super::App;
use crate::msg::{Msg, Shortcut};
use crate::services::sounds;
use crate::ui::{EditShared, Performance, problem_text};
use nanatype_audio::AudioStatus;
use nanatype_core::Cmd;
use nanatype_settings::{Hotkey, PerformanceSettings};
use std::sync::Arc;
use std::time::Duration;

impl App {
    pub(super) fn record_hotkey(&mut self, action: Option<Shortcut>) {
        self.ui.recording.set(action);
        self.apply_services();
    }

    pub(super) fn hotkey_captured(&mut self, hotkey: Hotkey) {
        if let Some(action) = self.ui.recording.get_untracked() {
            self.ui.recording.set(None);
            // A chord can belong to one action only.
            self.edit(move |s| action.bind(s, Some(hotkey)));
            self.apply_services();
        }
    }

    /// Applies the scheduling preferences and keeps what they achieved for
    /// the Output page. A preference that changed from `prev` and that the
    /// system refused is also reported as a notice.
    pub(super) fn apply_performance(&mut self, prev: Option<&PerformanceSettings>) {
        let wanted = self.settings.performance.clone();
        let (gpu_running, gpu_integrated) = self
            .ui
            .performance
            .with_untracked(|p| (p.gpu_running.clone(), p.gpu_integrated));
        let performance = Performance {
            gpu_high: nanatype_scheduling::apply_gpu(wanted.gpu_high),
            cpu: nanatype_scheduling::apply(wanted.cpu_high, wanted.cpu_performance_cores),
            gpu: nanatype_scheduling::gpu_choice(),
            gpu_running,
            gpu_integrated,
        };
        self.ui.performance.set(Arc::new(performance.clone()));
        let Some(prev) = prev else {
            return;
        };
        let mut problems = Vec::new();
        if wanted.gpu_high && !prev.gpu_high && !performance.gpu_high {
            problems.push(self.ui.now_t("perf-error-gpu"));
        }
        if wanted.cpu_high != prev.cpu_high
            && let Some(problem) = &performance.cpu.priority_error
        {
            problems.push(problem_text(self.ui, problem));
        }
        if wanted.cpu_performance_cores != prev.cpu_performance_cores
            && let Some(problem) = &performance.cpu.affinity_error
            && !problem.not_needed()
        {
            problems.push(problem_text(self.ui, problem));
        }
        for text in problems {
            self.notice(text, true);
        }
    }

    /// Names the renderer's GPU for the Output page, once per adapter/type
    /// change. Returns whether anything changed.
    #[cfg(windows)]
    pub(crate) fn note_gpu(&self, gpu: &nana_ui::GpuContext) -> bool {
        let info = gpu.wgpu().adapter_info();
        let integrated = matches!(
            info.device_type,
            nana_ui::wgpu::DeviceType::IntegratedGpu
        );
        if self.ui.performance.with_untracked(|p| {
            p.gpu_running.as_deref() == Some(info.name.as_str()) && p.gpu_integrated == integrated
        }) {
            return false;
        }
        let name = info.name.clone();
        self.ui.performance.edit(|p| {
            p.gpu_running = Some(name);
            p.gpu_integrated = integrated;
        });
        true
    }

    pub(super) fn copy_text(&mut self, text: String) {
        let ok = {
            use nana_ui_platform::ClipboardHost;
            nana_ui_platform::OsClipboard::new().write_text(&text)
        };
        if ok {
            let t = self.ui.now_t("common-copied");
            self.notice(t, false);
        } else {
            let t = self.ui.now_t("err-clipboard");
            self.notice(t, true);
        }
    }

    pub(super) fn play_sample(&mut self) {
        // Development aid: `NANATYPE_DEMO_MARKUP` plays that line instead.
        let line = std::env::var("NANATYPE_DEMO_MARKUP")
            .ok()
            .filter(|_| cfg!(debug_assertions))
            .unwrap_or_else(|| self.ui.now_t("output-sample-line"));
        self.run(Cmd::SendMarkup(line));
    }

    fn avatar_connected(&self, sink: nanatype_bridge::Sink) -> bool {
        self.ui.links.with_untracked(|l| {
            let link = match sink {
                nanatype_bridge::Sink::Vts => &l.vts,
                nanatype_bridge::Sink::NanaLive => &l.nanalive,
                nanatype_bridge::Sink::Osc | nanatype_bridge::Sink::WebSocket => return true,
            };
            matches!(link, crate::ui::LinkState::Connected(_))
        })
    }

    /// Turn the avatar app on if it is off, then ask it for a token.
    pub(super) fn avatar_authorize(&mut self, sink: nanatype_bridge::Sink) {
        use nanatype_bridge::Sink;
        match sink {
            Sink::Vts if !self.settings.integrations.vts.enabled => {
                self.edit(|s| s.integrations.vts.enabled = true)
            }
            Sink::NanaLive if !self.settings.integrations.nanalive.enabled => {
                self.edit(|s| s.integrations.nanalive.enabled = true)
            }
            _ => {}
        }
        if !self.avatar_connected(sink) {
            self.notice(self.ui.now_t("int-vts-authorize-pending"), false);
        }
        self.integrations.bridge.request_token(sink);
    }

    pub(super) fn avatar_refresh(&mut self, sink: nanatype_bridge::Sink) {
        if !self.avatar_connected(sink) {
            self.notice(self.ui.now_t("int-vts-refresh-offline"), true);
        }
        self.integrations.bridge.refresh_hotkeys(sink);
    }

    pub(super) fn tray_error_expired(&mut self, id: u64) {
        if self
            .shell
            .tray_error
            .as_ref()
            .is_some_and(|(e, _)| *e == id)
        {
            self.shell.tray_error = None;
        }
    }

    /// Package the logs off the UI thread; the result comes back as
    /// [`Msg::DiagnosticsExported`].
    pub(super) fn export_diagnostics(&mut self) {
        let paths = self.shell.paths.clone();
        let locale = self.ui.locale.get_untracked();
        let summary = crate::services::diagnostics::summary(&self.settings, locale.tag());
        let spawned =
            crate::plugins::try_background("nanatype-diagnostics", &self.ctx, move || {
                Msg::DiagnosticsExported(crate::services::diagnostics::export(&paths, &summary))
            });
        match spawned {
            Ok(_) => {
                let text = self.ui.now_t("diagnostics-exporting");
                self.notice(text, false);
            }
            Err(e) => self.diagnostics_exported(Err(e.to_string())),
        }
    }

    pub(super) fn diagnostics_exported(&mut self, result: Result<std::path::PathBuf, String>) {
        match result {
            Ok(archive) => {
                let name = archive
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let text = self.ui.tr("diagnostics-exported", &[("file", name.into())]);
                self.notice(text, false);
                crate::services::reveal(&self.shell.paths.logs);
            }
            Err(e) => {
                let text = self
                    .ui
                    .tr("diagnostics-export-failed", &[("message", e.into())]);
                self.notice(text, true);
            }
        }
    }

    /// Point out, once, that the last run crashed and a package can be sent.
    pub(super) fn notice_unseen_crash(&mut self) {
        if let Some(at) = crate::services::diagnostics::unseen_crash(&self.settings) {
            let text = self.ui.now_t("diagnostics-crash-notice");
            self.notice(text, true);
            self.edit(move |s| s.diagnostics.crash_seen = at);
        }
    }

    pub(super) fn audio_status(&mut self, status: AudioStatus) {
        match &status {
            AudioStatus::Running { rate, .. } => {
                nanatype_diag::event!(crate::diag::AUDIO_RUNNING, rate = *rate)
            }
            AudioStatus::Lost(e) => {
                nanatype_diag::report!(crate::diag::AUDIO_FAILED, lost = true; "{e}")
            }
            AudioStatus::Failed(e) => {
                nanatype_diag::report!(crate::diag::AUDIO_FAILED, lost = false; "{e}")
            }
        }
        let text = match &status {
            AudioStatus::Running { device, rate } => format!("{device} · {rate} Hz"),
            AudioStatus::Lost(e) | AudioStatus::Failed(e) => {
                let t = self.ui.tr("err-audio", &[("message", e.as_str().into())]);
                self.notice(t.clone(), true);
                t
            }
        };
        if matches!(status, AudioStatus::Running { .. }) {
            // A fresh stream starts with an empty mixer.
            sounds::install(&self.session.audio, &Vec::new(), &self.session.bank);
            self.audio_levels();
        }
        let devices = nanatype_audio::list_devices();
        self.ui.audio_status.edit(|a| {
            a.label = text;
            a.devices = devices;
        });
    }

    pub(super) fn quit(&mut self) {
        self.session.speech.service.stop();
        self.shell.quitting = true;
        crate::ui::shader_effects::close_guard();
        self.save_geometry();
        self.shell.persist.flush(Duration::from_secs(2));
        nanatype_diag::marker("quit");
        nanatype_diag::flush_for_exit();
    }
}
