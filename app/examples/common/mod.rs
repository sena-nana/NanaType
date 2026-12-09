//! Helpers shared by the measurement examples: `mod common;` in each one.
#![allow(dead_code)]

use nana_ui::runtime::view::Mount;
use nana_ui::runtime::{DocumentId, RuntimeDocument};

/// Sample count, median, 95th percentile and maximum of millisecond timings;
/// `null` when nothing was measured.
pub fn distribution(mut samples: Vec<f64>) -> serde_json::Value {
    if samples.is_empty() {
        return serde_json::Value::Null;
    }
    samples.sort_by(f64::total_cmp);
    serde_json::json!({
        "samples": samples.len(),
        "median_ms": samples[samples.len() / 2],
        "p95_ms": samples[samples.len() * 95 / 100],
        "max_ms": samples.last(),
    })
}

/// Allocate and mount a [`RuntimeDocument`], optionally installing theme tokens.
pub fn mount_doc<M: Mount>(
    id: u64,
    themed: Option<bool>,
    view: impl FnOnce() -> M,
) -> RuntimeDocument {
    let doc_id = DocumentId::new(id).unwrap();
    let mut doc = RuntimeDocument::new(doc_id);
    if let Some(dark) = themed {
        doc.context_mut()
            .set_theme_tokens(nanatype::ui::kit::theme::compile(dark))
            .unwrap();
    }
    doc.context_mut().mount_view_root(doc_id, view).unwrap();
    doc
}

/// Wait until background shader compilation drains, up to `timeout`.
pub fn wait_for_shaders(timeout: std::time::Duration) {
    let started = std::time::Instant::now();
    while nanatype::ui::shader_effects::cache_stats().pending > 0 && started.elapsed() < timeout {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        nanatype::ui::shader_effects::cache_stats().pending,
        0,
        "compiler timed out"
    );
}
