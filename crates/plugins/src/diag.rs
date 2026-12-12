//! In-process QuickJS-NG plugin runtime diagnostics (docs/logging.md).

use nanatype_diag::domains::PLUGINS;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

pub static RUNTIME_READY: EventDescriptor = EventDescriptor::new(
    PLUGINS,
    1,
    "plugins.runtime_ready",
    Severity::Info,
    &[FieldDescriptor::u64("startup_us")],
);

/// A plugin instance failed to initialize or trapped in the runtime.
pub static RUNTIME_FAILED: EventDescriptor = EventDescriptor::new(
    PLUGINS,
    2,
    "plugins.runtime_failed",
    Severity::Warn,
    // 0 starting, 1 running.
    &[FieldDescriptor::u64("stage")],
);

/// The plugin's own script failed (a JS error or a broken budget).
pub static SCRIPT_ERROR: EventDescriptor =
    EventDescriptor::new(PLUGINS, 3, "plugins.script_error", Severity::Warn, &[]);

/// Repeated Fuel/Epoch timeouts or OOM tripped this package's circuit breaker.
pub static CIRCUIT_OPEN: EventDescriptor = EventDescriptor::new(
    PLUGINS,
    4,
    "plugins.circuit_open",
    Severity::Warn,
    &[FieldDescriptor::u64("failures")],
);

pub static EVENTS: &[&EventDescriptor] = &[
    &RUNTIME_READY,
    &RUNTIME_FAILED,
    &SCRIPT_ERROR,
    &CIRCUIT_OPEN,
];
