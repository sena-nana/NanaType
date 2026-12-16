//! Spout2 (Windows) and Syphon (macOS) output of the dialogue, history,
//! danmaku, lyrics, and custom scene overlays.
//!
//! NanaUI paints each window's own scene a second time into an offscreen
//! texture. On Windows that texture is exported as a DX12 shared handle and
//! handed to a Spout sender. On macOS the same-device texture is blitted into
//! a Syphon server on the Metal queue. Nothing is read back to the CPU, and
//! output keeps flowing while the window is hidden.

pub mod config;
#[cfg(all(windows, debug_assertions))]
pub mod probe;
#[cfg(any(windows, test))]
mod spout;
#[cfg(target_os = "macos")]
mod syphon;

use std::collections::HashMap;
use std::sync::Arc;

use crate::i18n::Locale;
use nana_ui::runtime::view::Signal;
use nana_ui::{GpuContext, WindowOutputConfig, WindowOutputFrame, WindowOutputStatus};
use nanatype_settings::{Settings, SpoutOutput};

pub use config::{
    OutputStatuses, RuntimeOutputSizes, SPOUT_ERROR_KEYS, SYPHON_ERROR_KEYS, config,
    name_conflicts, settings_for,
};
pub(crate) use config::{ResolvedOutput, resolve};

use crate::ui::{I18N, LinkState};
use crate::windows::OverlayId;

#[derive(Debug, Default)]
pub struct PublishOutcome {
    pub error: Option<(&'static str, String)>,
    pub perf: Option<(bool, f64)>,
}

#[derive(Debug, Default)]
pub struct FrameReport {
    pub active: bool,
    pub outcome: PublishOutcome,
    pub cleanup_schedule: Option<Option<u64>>,
    pub needs_cleanup_now: bool,
}

/// Platform-specific offscreen output backend (Spout2 on Windows, Syphon on macOS).
pub trait OutputTransport {
    fn sync(
        &mut self,
        s: &Settings,
        runtime_sizes: &RuntimeOutputSizes,
        live: &[(OverlayId, &SpoutOutput)],
    );

    fn paused_output(&self, _id: &OverlayId, _now: u64) -> Option<&SpoutOutput> {
        None
    }

    fn paused_config(
        &self,
        _id: &OverlayId,
        _s: &Settings,
        _runtime_sizes: &RuntimeOutputSizes,
    ) -> Option<WindowOutputConfig> {
        None
    }

    fn cleanup_deadline(&self) -> Option<u64> {
        None
    }

    fn prepare(
        &mut self,
        _s: &Settings,
        _runtime_sizes: &RuntimeOutputSizes,
        _gpu: &GpuContext,
        _locale: Locale,
    ) -> Vec<(OverlayId, LinkState)> {
        Vec::new()
    }

    fn publish(
        &mut self,
        id: &OverlayId,
        out: &SpoutOutput,
        runtime_size: Option<[u32; 2]>,
        frame: &WindowOutputFrame,
        gpu: &GpuContext,
    ) -> PublishOutcome;

    fn status_override(
        &self,
        _id: &OverlayId,
        _base: &LinkState,
        _locale: Locale,
    ) -> Option<LinkState> {
        None
    }

    fn take_recovered(&mut self) -> Vec<OverlayId> {
        Vec::new()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
#[derive(Default)]
struct NullTransport;

#[cfg(not(any(windows, target_os = "macos")))]
impl OutputTransport for NullTransport {
    fn sync(
        &mut self,
        _s: &Settings,
        _runtime_sizes: &RuntimeOutputSizes,
        _live: &[(OverlayId, &SpoutOutput)],
    ) {
    }

    fn publish(
        &mut self,
        _id: &OverlayId,
        _out: &SpoutOutput,
        _runtime_size: Option<[u32; 2]>,
        _frame: &WindowOutputFrame,
        _gpu: &GpuContext,
    ) -> PublishOutcome {
        PublishOutcome::default()
    }
}

#[cfg(windows)]
type PlatformTransport = spout::SpoutTransport;
#[cfg(target_os = "macos")]
type PlatformTransport = syphon::Outputs;
#[cfg(not(any(windows, target_os = "macos")))]
type PlatformTransport = NullTransport;

#[derive(Default)]
pub struct OutputManager {
    names: HashMap<OverlayId, String>,
    /// Last status reported by NanaUI per overlay, kept as the single source of truth
    /// so recovering senders restore without a duplicate shadow map.
    base_statuses: HashMap<OverlayId, LinkState>,
    cleanup_scheduled: Option<u64>,
    pub status: OutputStatuses,
    transport: PlatformTransport,
}

fn t(locale: Locale, key: &str) -> String {
    I18N.t_in(locale, key)
}

impl OutputManager {
    pub fn sync(
        &mut self,
        s: &Settings,
        runtime_sizes: &RuntimeOutputSizes,
        locale: Locale,
        output_status: Option<Signal<Arc<OutputStatuses>>>,
    ) {
        let targets = OverlayId::all_in(s);
        let mut live = Vec::new();
        for id in &targets {
            if let Some(out) = resolve(id, s).output() {
                live.push((id.clone(), out));
            }
        }
        OutputTransport::sync(&mut self.transport, s, runtime_sizes, &live);
        self.names.retain(|id, _| targets.contains(id));
        self.base_statuses.retain(|id, _| targets.contains(id));
        self.status.retain_ids(&targets);
        for id in targets {
            let resolved = resolve(&id, s);
            let wanted = resolved.output();
            let renamed = wanted.is_some_and(|o| self.names.get(&id) != Some(&o.name));
            let state = match resolved {
                ResolvedOutput::Off => LinkState::Off,
                ResolvedOutput::Invalid(key) => LinkState::Error(t(locale, key)),
                ResolvedOutput::Ready(_) if renamed => LinkState::Connecting,
                ResolvedOutput::Ready(_) => match self.status.get(&id) {
                    LinkState::Off => LinkState::Connecting,
                    state => state.clone(),
                },
            };
            if let Some(out) = wanted {
                if renamed {
                    self.names.insert(id.clone(), out.name.clone());
                    self.base_statuses.insert(id.clone(), LinkState::Connecting);
                }
            } else {
                self.names.remove(&id);
                self.base_statuses.remove(&id);
            }
            self.status.set(&id, state);
        }
        if let Some(sig) = output_status {
            self.publish_status(sig);
        }
    }

    pub fn take_cleanup_schedule(&mut self) -> Option<Option<u64>> {
        let next = self.transport.cleanup_deadline();
        if next != self.cleanup_scheduled {
            self.cleanup_scheduled = next;
            Some(next)
        } else {
            None
        }
    }

    pub(crate) fn config(
        &self,
        id: &OverlayId,
        s: &Settings,
        runtime_sizes: &RuntimeOutputSizes,
    ) -> Option<WindowOutputConfig> {
        let resolved = resolve(id, s);
        if let Some(cfg) = resolved.config(runtime_sizes.get(id)) {
            return Some(cfg);
        }
        if matches!(resolved, ResolvedOutput::Off) {
            return self.transport.paused_config(id, s, runtime_sizes);
        }
        None
    }

    pub fn status_changed(
        &mut self,
        id: &OverlayId,
        status: &WindowOutputStatus,
        locale: Locale,
        output_status: Option<Signal<Arc<OutputStatuses>>>,
    ) {
        if let Some(base) = crate::ui::link_text::spout(locale, status) {
            self.base_statuses.insert(id.clone(), base.clone());
            let effective = self
                .transport
                .status_override(id, &base, locale)
                .unwrap_or(base);
            if self.status.set(id, effective)
                && let Some(sig) = output_status
            {
                self.publish_status(sig);
            }
        }
    }

    fn apply_recovered(&mut self) -> bool {
        let mut changed = false;
        for id in self.transport.take_recovered() {
            let base = self
                .base_statuses
                .get(&id)
                .cloned()
                .unwrap_or(LinkState::Connecting);
            changed |= self.status.set(&id, base);
        }
        changed
    }

    pub(crate) fn prepare(
        &mut self,
        s: &Settings,
        runtime_sizes: &RuntimeOutputSizes,
        gpu: &GpuContext,
        locale: Locale,
        output_status: Signal<Arc<OutputStatuses>>,
    ) {
        let failures = self.transport.prepare(s, runtime_sizes, gpu, locale);
        let mut changed = false;
        for (id, state) in failures {
            changed |= self.status.set(&id, state);
        }
        changed |= self.apply_recovered();
        if changed {
            self.publish_status(output_status);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_frame(
        &mut self,
        id: &OverlayId,
        s: &Settings,
        runtime_sizes: &RuntimeOutputSizes,
        frame: &WindowOutputFrame,
        gpu: &GpuContext,
        locale: Locale,
        now: u64,
        output_status: Signal<Arc<OutputStatuses>>,
    ) -> FrameReport {
        let paused = self.transport.paused_output(id, now).cloned();
        let Some(out) = resolve(id, s).output().or(paused.as_ref()) else {
            return FrameReport::default();
        };
        let outcome = self.publish_frame(
            id,
            out,
            runtime_sizes.get(id),
            frame,
            gpu,
            locale,
            output_status,
        );
        let cleanup_schedule = self.take_cleanup_schedule();
        let needs_cleanup_now = paused.is_some() && self.transport.paused_output(id, now).is_none();
        FrameReport {
            active: true,
            outcome,
            cleanup_schedule,
            needs_cleanup_now,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn publish_frame(
        &mut self,
        id: &OverlayId,
        out: &SpoutOutput,
        runtime_size: Option<[u32; 2]>,
        frame: &WindowOutputFrame,
        gpu: &GpuContext,
        locale: Locale,
        output_status: Signal<Arc<OutputStatuses>>,
    ) -> PublishOutcome {
        let outcome =
            OutputTransport::publish(&mut self.transport, id, out, runtime_size, frame, gpu);
        let mut changed = false;
        if let Some((key, _)) = &outcome.error {
            changed |= self
                .status
                .set(id, crate::ui::link_text::spout_send(locale, key));
        }
        changed |= self.apply_recovered();
        if changed {
            self.publish_status(output_status);
        }
        outcome
    }

    fn publish_status(&self, output_status: Signal<Arc<OutputStatuses>>) {
        if output_status.with_untracked(|cur| **cur != self.status) {
            output_status.set(Arc::new(self.status.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nana_ui::{WindowOutputAlpha, WindowOutputExtent};
    use nanatype_settings::SceneOverlayConfig;

    #[test]
    fn invalid_names_and_renames_share_configuration_and_sender_lifetime() {
        if !(cfg!(windows) || cfg!(target_os = "macos")) {
            return;
        }
        let mut settings = Settings::default();
        let sizes = RuntimeOutputSizes::default();
        settings.output.display.enabled = true;
        settings.output.display.name = "   ".into();
        let mut outputs = OutputManager::default();
        outputs.sync(&settings, &sizes, Locale::ZhCn, None);
        assert!(config(&OverlayId::Display, &settings).is_none());
        assert!(outputs.names.is_empty());
        assert_eq!(
            outputs.status.get(&OverlayId::Display),
            &LinkState::Error(t(Locale::ZhCn, "spout-error-name"))
        );
        settings.output.display.name = "Renamed".into();
        outputs.sync(&settings, &sizes, Locale::ZhCn, None);
        assert!(config(&OverlayId::Display, &settings).unwrap().while_hidden);
        assert_eq!(
            outputs.status.get(&OverlayId::Display),
            &LinkState::Connecting
        );
        outputs
            .status
            .set(&OverlayId::Display, LinkState::Connected("ready".into()));
        outputs.sync(&settings, &sizes, Locale::ZhCn, None);
        assert!(matches!(
            outputs.status.get(&OverlayId::Display),
            LinkState::Connected(_)
        ));
        settings.output.display.name = "Renamed again".into();
        outputs.sync(&settings, &sizes, Locale::ZhCn, None);
        assert_eq!(
            outputs.status.get(&OverlayId::Display),
            &LinkState::Connecting
        );
        assert_eq!(outputs.names[&OverlayId::Display], "Renamed again");
    }

    #[test]
    fn independent_outputs_keep_their_size_and_alpha() {
        if !(cfg!(windows) || cfg!(target_os = "macos")) {
            return;
        }
        let mut s = Settings::default();
        s.output.display.enabled = true;
        s.output.display.size = Some([1280, 720]);
        s.output.history.enabled = true;
        s.output.history.size = Some([640, 360]);
        s.output.history.straight_alpha = true;
        let own = config(&OverlayId::Display, &s).unwrap();
        let hist = config(&OverlayId::History, &s).unwrap();
        assert_eq!(
            own.extent,
            WindowOutputExtent::Fixed {
                width: 1280,
                height: 720
            }
        );
        assert_eq!(
            hist.extent,
            WindowOutputExtent::Fixed {
                width: 640,
                height: 360
            }
        );
        assert_eq!(own.alpha, WindowOutputAlpha::Premultiplied);
        assert_eq!(hist.alpha, WindowOutputAlpha::Straight);
        assert!(own.while_hidden && hist.while_hidden);
        s.output.history.enabled = false;
        assert!(config(&OverlayId::History, &s).is_none());
        assert_eq!(config(&OverlayId::Display, &s), Some(own));
    }

    #[test]
    fn duplicate_enabled_names_are_rejected_across_builtin_and_custom() {
        let mut s = Settings::default();
        let sizes = RuntimeOutputSizes::default();
        s.output.display.enabled = true;
        s.output.history.enabled = true;
        s.output.history.name = s.output.display.name.clone();
        assert!(name_conflicts(&OverlayId::Display, &s));
        assert!(name_conflicts(&OverlayId::History, &s));
        assert!(!name_conflicts(&OverlayId::Danmaku, &s));
        assert!(config(&OverlayId::Display, &s).is_none());
        assert!(config(&OverlayId::History, &s).is_none());
        let mut outputs = OutputManager::default();
        outputs.sync(&s, &sizes, Locale::ZhCn, None);
        assert!(matches!(
            outputs.status.get(&OverlayId::History),
            LinkState::Error(_)
        ));
        s.output.history.enabled = false;
        assert!(!name_conflicts(&OverlayId::Display, &s));

        // Custom overlays participate in global sender name conflict checks too.
        s.overlays.custom.push(SceneOverlayConfig {
            id: "scene-1".into(),
            ..Default::default()
        });
        s.output.custom.insert(
            "scene-1".into(),
            SpoutOutput {
                enabled: true,
                name: s.output.display.name.clone(),
                ..Default::default()
            },
        );
        let custom = OverlayId::Custom("scene-1".into());
        assert!(name_conflicts(&OverlayId::Display, &s));
        assert!(name_conflicts(&custom, &s));
        assert!(config(&custom, &s).is_none());

        let custom_out = s.output.custom.get_mut("scene-1").unwrap();
        custom_out.name = "NanaType Scene 1".into();
        custom_out.size = Some([960, 540]);
        custom_out.straight_alpha = true;
        assert!(!name_conflicts(&OverlayId::Display, &s));
        assert!(!name_conflicts(&custom, &s));
        if cfg!(windows) || cfg!(target_os = "macos") {
            let cfg = config(&custom, &s).unwrap();
            assert_eq!(
                cfg.extent,
                WindowOutputExtent::Fixed {
                    width: 960,
                    height: 540
                }
            );
            assert_eq!(cfg.alpha, WindowOutputAlpha::Straight);
            outputs.sync(&s, &sizes, Locale::EnUs, None);
            assert_eq!(outputs.status.get(&custom), &LinkState::Connecting);
        }

        // Removing the custom overlay prunes its status entry cleanly.
        s.overlays.custom.clear();
        outputs.sync(&s, &sizes, Locale::EnUs, None);
        assert_eq!(outputs.status.get(&custom), &LinkState::Off);
    }

    #[test]
    fn separate_danmaku_output_follows_separate_mode() {
        if !(cfg!(windows) || cfg!(target_os = "macos")) {
            return;
        }
        let mut s = Settings::default();
        let sizes = RuntimeOutputSizes::default();
        s.output.danmaku.enabled = true;
        let mut outputs = OutputManager::default();
        outputs.sync(&s, &sizes, Locale::ZhCn, None);
        assert!(matches!(
            outputs.status.get(&OverlayId::Danmaku),
            LinkState::Off
        ));
        assert!(config(&OverlayId::Danmaku, &s).is_none());

        s.history.chat.separate = true;
        outputs.sync(&s, &sizes, Locale::ZhCn, None);
        assert!(matches!(
            outputs.status.get(&OverlayId::Danmaku),
            LinkState::Connecting
        ));
        assert!(config(&OverlayId::Danmaku, &s).is_some());

        let mut prev_s = s.clone();
        prev_s.history.chat.separate = false;
        prev_s.output.danmaku.enabled = false;
        outputs.sync(&prev_s, &sizes, Locale::ZhCn, None);
        assert!(matches!(
            outputs.status.get(&OverlayId::Danmaku),
            LinkState::Off
        ));
    }
}
