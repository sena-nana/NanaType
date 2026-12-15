//! In-process QuickJS-NG Wasm plugins. Zero ambient authority; only bounded
//! state diffs, packed binary canvas draw commands, and host data messages cross
//! the boundary.
#![deny(unsafe_code)]

pub mod diag;
mod protocol;
mod runtime;
mod scheduler;

pub use protocol::*;
pub use runtime::{
    DEFAULT_EPOCH_DEADLINE_TICKS, DEFAULT_FUEL, DEFAULT_INIT_EPOCH_DEADLINE_TICKS,
    DEFAULT_INIT_FUEL, Dispatch, FailureKind, HostEventInput, JsSandbox, SandboxConfig,
    classify_error,
};
pub use scheduler::{BroadcastReport, PluginScheduler, PluginSpec, ResponseCallback};
