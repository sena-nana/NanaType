use std::collections::HashMap;

use nana_ui::{WindowOutputAlpha, WindowOutputConfig, WindowOutputExport, WindowOutputExtent};
use nanatype_settings::{Settings, SpoutOutput};

use crate::ui::LinkState;
use crate::windows::OverlayId;

/// What a Spout sender's failure is called, one key per kind of failure.
pub const SPOUT_ERROR_KEYS: [&str; 6] = [
    "output-spout-unsupported",
    "spout-error-backend",
    "spout-error-interop",
    "spout-error-format",
    "spout-error-publish",
    "spout-error-name",
];

/// Syphon failures. Kept beside the Spout keys so every locale is checked.
pub const SYPHON_ERROR_KEYS: [&str; 2] = ["output-syphon-start", "output-syphon-publish"];

/// Live OBS bounding-box sizes per output overlay, kept outside persisted [`Settings`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimeOutputSizes {
    sizes: HashMap<OverlayId, [u32; 2]>,
}

impl RuntimeOutputSizes {
    pub fn get(&self, id: &OverlayId) -> Option<[u32; 2]> {
        self.sizes.get(id).copied()
    }

    pub fn set(&mut self, id: &OverlayId, size: Option<[u32; 2]>) -> bool {
        match size {
            Some(sz) => {
                if self.sizes.get(id) == Some(&sz) {
                    false
                } else {
                    self.sizes.insert(id.clone(), sz);
                    true
                }
            }
            None => self.sizes.remove(id).is_some(),
        }
    }

    pub fn retain_ids(&mut self, valid: &[OverlayId]) {
        self.sizes.retain(|id, _| valid.contains(id));
    }

    pub fn extent_for(&self, id: &OverlayId, out: &SpoutOutput) -> Option<[u32; 2]> {
        self.get(id).or(out.size)
    }
}

/// Dedicated UI status map for Spout/Syphon outputs, independent of other domain statuses.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutputStatuses {
    statuses: HashMap<OverlayId, LinkState>,
}

impl OutputStatuses {
    pub fn get(&self, id: &OverlayId) -> &LinkState {
        self.statuses.get(id).unwrap_or(&LinkState::Off)
    }

    pub fn set(&mut self, id: &OverlayId, state: LinkState) -> bool {
        if self.get(id) == &state {
            return false;
        }
        if state == LinkState::Off {
            self.statuses.remove(id);
        } else {
            self.statuses.insert(id.clone(), state);
        }
        true
    }

    pub fn retain_ids(&mut self, valid: &[OverlayId]) {
        self.statuses.retain(|id, _| valid.contains(id));
    }

    pub fn any_connecting(&self) -> bool {
        self.statuses.values().any(|s| *s == LinkState::Connecting)
    }
}

pub fn settings_for<'a>(id: &OverlayId, s: &'a Settings) -> Option<&'a SpoutOutput> {
    id.output(s)
}

/// Whether `id`'s window has someone to show: always for built-in display/history
/// and active custom overlays, conditional for danmaku/lyrics.
pub(crate) fn active_window(id: &OverlayId, s: &Settings) -> bool {
    id.active_in(s)
}

pub fn name_conflicts(id: &OverlayId, s: &Settings) -> bool {
    let Some(output) = settings_for(id, s) else {
        return false;
    };
    OverlayId::all_in(s)
        .into_iter()
        .filter(|other| other != id && active_window(other, s))
        .filter_map(|other| settings_for(&other, s))
        .any(|other| {
            output.enabled
                && other.enabled
                && !output.name.trim().is_empty()
                && output.name.trim() == other.name.trim()
        })
}

pub fn config(id: &OverlayId, s: &Settings) -> Option<WindowOutputConfig> {
    resolve(id, s).config(None)
}

#[derive(Clone, Copy)]
pub(crate) enum ResolvedOutput<'a> {
    Off,
    Invalid(&'static str),
    Ready(&'a SpoutOutput),
}

/// Configuration, sender lifetime and frame delivery share this decision.
pub(crate) fn resolve<'a>(id: &OverlayId, s: &'a Settings) -> ResolvedOutput<'a> {
    let Some(out) = settings_for(id, s).filter(|o| o.enabled && active_window(id, s)) else {
        return ResolvedOutput::Off;
    };
    if !(cfg!(windows) || cfg!(target_os = "macos")) {
        ResolvedOutput::Invalid("output-spout-unsupported")
    } else if out.name.trim().is_empty() {
        ResolvedOutput::Invalid("spout-error-name")
    } else if name_conflicts(id, s) {
        ResolvedOutput::Invalid("output-name-conflict")
    } else {
        ResolvedOutput::Ready(out)
    }
}

impl<'a> ResolvedOutput<'a> {
    pub(crate) fn output(self) -> Option<&'a SpoutOutput> {
        match self {
            Self::Ready(out) => Some(out),
            _ => None,
        }
    }

    pub(crate) fn config(self, runtime_size: Option<[u32; 2]>) -> Option<WindowOutputConfig> {
        let out = self.output()?;
        let extent = match runtime_size.or(out.size) {
            Some([width, height]) => WindowOutputExtent::Fixed { width, height },
            None => WindowOutputExtent::MatchWindow,
        };
        // Windows shares a DX12 texture. macOS blits the same-device texture
        // into Syphon; NanaUI has no Metal export token.
        let export = if cfg!(windows) {
            WindowOutputExport::Native
        } else {
            WindowOutputExport::SameDevice
        };
        Some(
            WindowOutputConfig::default()
                .with_extent(extent)
                .with_alpha(if out.straight_alpha {
                    WindowOutputAlpha::Straight
                } else {
                    WindowOutputAlpha::Premultiplied
                })
                .with_export(export)
                .while_hidden(true),
        )
    }
}
