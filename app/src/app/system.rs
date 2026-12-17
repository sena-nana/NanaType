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
        self.ui.settings_ui.recording.set(action);
        self.apply_hotkeys();
    }

    pub(super) fn hotkey_captured(&mut self, hotkey: Hotkey) {
        if let Some(action) = self.ui.settings_ui.recording.get_untracked() {
            self.ui.settings_ui.recording.set(None);
            // A chord can belong to one action only.
            let mut next = self.settings.clone();
            action.bind(&mut next, Some(hotkey));
            if !self.commit_settings(next) {
                self.apply_hotkeys();
            }
        }
    }

    /// Applies the scheduling preferences and keeps what they achieved for
    /// the Output page. A preference that changed from `prev` and that the
    /// system refused is also reported as a notice.
    pub(super) fn apply_performance(&mut self, prev: Option<&PerformanceSettings>) {
        let wanted = self.settings.performance.clone();
        let (gpu_running, gpu_integrated) = self
            .ui
            .status
            .performance
            .with_untracked(|p| (p.gpu_running.clone(), p.gpu_integrated));
        let performance = Performance {
            gpu_high: crate::scheduling::apply_gpu(wanted.gpu_high),
            cpu: crate::scheduling::apply(wanted.cpu_high, wanted.cpu_performance_cores),
            gpu: crate::scheduling::gpu_choice(),
            gpu_running,
            gpu_integrated,
        };
        self.ui
            .status
            .performance
            .set(Arc::new(performance.clone()));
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
        let integrated = matches!(info.device_type, nana_ui::wgpu::DeviceType::IntegratedGpu);
        if self.ui.status.performance.with_untracked(|p| {
            p.gpu_running.as_deref() == Some(info.name.as_str()) && p.gpu_integrated == integrated
        }) {
            return false;
        }
        let name = info.name.clone();
        self.ui.status.performance.edit(|p| {
            p.gpu_running = Some(name);
            p.gpu_integrated = integrated;
        });
        true
    }

    pub(super) fn copy_text(&mut self, text: String) {
        let ok = crate::app::draft::SharedClipboard.write_text(&text).is_ok();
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
        self.ui.status.links.with_untracked(|l| {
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
                self.settings_msg(crate::msg::SettingsMsg::SetAvatarEnabled {
                    sink,
                    enabled: true,
                });
            }
            Sink::NanaLive if !self.settings.integrations.nanalive.enabled => {
                self.settings_msg(crate::msg::SettingsMsg::SetAvatarEnabled {
                    sink,
                    enabled: true,
                });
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
            self.mark_dirty(crate::app::AppDirty::TRAY);
        }
    }

    /// Package the logs off the UI thread; the result comes back as
    /// [`Msg::DiagnosticsExported`].
    pub(super) fn export_diagnostics(&mut self) {
        let paths = self.shell.paths.clone();
        let locale = self.ui.chrome.locale.get_untracked();
        let summary = crate::services::diagnostics::summary(&self.settings, locale.tag());
        let spawned = crate::bg::try_background("nanatype-diagnostics", &self.ctx, move || {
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
                crate::shell::reveal(&self.shell.paths.logs);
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
            let mut next = self.settings.clone();
            next.diagnostics.crash_seen = at;
            self.commit_settings(next);
        }
    }

    pub(super) fn refresh_audio_devices(&mut self) {
        self.session.audio_devices_ticket = self.session.audio_devices_ticket.wrapping_add(1);
        let ticket = self.session.audio_devices_ticket;
        crate::bg::background("nanatype-audio-devices", &self.ctx, move || {
            let devices = nanatype_audio::list_devices();
            crate::msg::Msg::System(crate::msg::SystemMsg::AudioDevicesListed { ticket, devices })
        });
    }

    pub(super) fn handle_secret_event(&mut self, event: super::secret::SecretEvent) {
        use super::secret::{SecretEvent, SecretOp, SecretSlot};
        use crate::ui::BliveFeedKind;

        match event {
            SecretEvent::Loaded {
                slot,
                generation,
                value,
            } => match slot {
                SecretSlot::ObsPassword => {
                    if self
                        .integrations
                        .obs_password
                        .apply_loaded(generation, value)
                    {
                        self.obs_configure();
                    }
                }
                SecretSlot::BlivechatAuth => {
                    if self
                        .integrations
                        .blive
                        .blivechat_auth
                        .apply_loaded(generation, value)
                    {
                        self.integrations.blive.configure(
                            BliveFeedKind::Blivechat,
                            self.ui,
                            &self.settings,
                        );
                    }
                }
                SecretSlot::LaplaceToken => {
                    if self
                        .integrations
                        .blive
                        .laplace_token
                        .apply_loaded(generation, value)
                    {
                        self.integrations.blive.configure(
                            BliveFeedKind::Laplace,
                            self.ui,
                            &self.settings,
                        );
                    }
                }
            },
            SecretEvent::WriteFailed {
                slot,
                op: SecretOp::Save,
                ..
            } => {
                let key = match slot {
                    SecretSlot::ObsPassword => "obs-password-not-stored",
                    SecretSlot::BlivechatAuth => "int-blive-auth-not-stored",
                    SecretSlot::LaplaceToken => "int-laplace-token-not-stored",
                };
                let text = self.ui.now_t(key);
                self.notice(text, true);
            }
            SecretEvent::WriteFailed {
                op: SecretOp::Clear,
                ..
            } => {}
        }
    }

    pub(super) fn audio_status(&mut self, status: AudioStatus) {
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
        self.ui.status.audio.edit(|a| {
            a.label = text;
        });
        self.refresh_audio_devices();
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
