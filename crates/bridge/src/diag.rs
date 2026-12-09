//! Expression and output bridge diagnostics (`bridge.*`).

use nanatype_diag::domains::BRIDGE;
use nanatype_diag::{EventDescriptor, FieldDescriptor, Severity};

/// A bridge sink failed or dropped its connection.
pub static SINK_ERROR: EventDescriptor = EventDescriptor::new(
    BRIDGE,
    1,
    "bridge.sink_error",
    Severity::Warn,
    // 0 = vts, 1 = osc, 2 = websocket, 3 = nanalive.
    &[FieldDescriptor::u64("sink")],
);

pub(crate) fn sink_code(sink: crate::Sink) -> u64 {
    match sink {
        crate::Sink::Vts => 0,
        crate::Sink::Osc => 1,
        crate::Sink::WebSocket => 2,
        crate::Sink::NanaLive => 3,
    }
}

pub static EVENTS: &[&EventDescriptor] = &[&SINK_ERROR];
