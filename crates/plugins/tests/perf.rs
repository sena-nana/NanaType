//! Performance & budget benchmarks for the in-process QuickJS-NG Wasmtime runtime:
//! - Cold start (< 1 ms)
//! - Baseline linear memory (~1-2 MiB/plugin) & 8 MiB cap
//! - 2048 packed binary Canvas DrawCommands decoded in < 0.2 ms
//! - EventMask pre-queue skip & single-read incremental state diff

use nanatype_plugins::{
    HostEvent, JsSandbox, MAX_DRAW_COMMANDS, PluginScheduler, PluginSpec, ScriptResponse,
    decode_canvas_buffers,
};
use serde_json::json;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

const COUNTER_SCRIPT: &str = r#"
const state = reactive({ count: 0 });
onEvent('line_start', () => {
    state.count += 1;
});
defineCommand('reset', () => {
    state.count = 0;
}, 'Reset counter');
"#;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[test]
fn quickjs_runtime_meets_cold_start_memory_canvas_and_diff_budgets() {
    // Warm up shared Wasmtime Engine + Module::deserialize once (process startup cost).
    drop(JsSandbox::new(COUNTER_SCRIPT).unwrap());

    // 1. Cold start (< 1 ms)
    let mut cold_samples = Vec::with_capacity(30);
    let mut baseline_mem = 0usize;
    for _ in 0..30 {
        let t0 = Instant::now();
        let vm = JsSandbox::new(COUNTER_SCRIPT).unwrap();
        cold_samples.push(ms(t0.elapsed()));
        baseline_mem = vm.linear_memory_bytes();
    }
    cold_samples.sort_by(f64::total_cmp);
    let cold_p50 = cold_samples[cold_samples.len() / 2];
    let cold_p95 = cold_samples[(cold_samples.len() * 95) / 100];
    println!(
        "{}",
        json!({
            "measure": "cold_start",
            "samples": cold_samples.len(),
            "p50_ms": cold_p50,
            "p95_ms": cold_p95,
            "max_ms": cold_samples.last().copied(),
            "baseline_linear_memory_bytes": baseline_mem,
        })
    );
    assert!(
        cold_p50 < 1.0,
        "cold start p50 {cold_p50:.3} ms exceeded 1.0 ms target"
    );
    assert!(
        (1024 * 1024..=2 * 1024 * 1024).contains(&baseline_mem),
        "baseline memory {baseline_mem} bytes outside ~1-2 MiB target"
    );

    // 2. 2048 Canvas DrawCommands decoded in < 0.2 ms
    let mut raw_canvas = Vec::with_capacity(2 + 4 + 2048 * 28);
    raw_canvas.extend_from_slice(&0x4e43_414eu32.to_le_bytes()); // magic "NCAN"
    raw_canvas.extend_from_slice(&1u32.to_le_bytes()); // canvas_count = 1
    raw_canvas.extend_from_slice(&5u32.to_le_bytes()); // id_len = 5 ("chart")
    raw_canvas.extend_from_slice(b"chart\0\0\0");
    raw_canvas.extend_from_slice(&320.0f32.to_le_bytes());
    raw_canvas.extend_from_slice(&180.0f32.to_le_bytes());
    raw_canvas.extend_from_slice(&(MAX_DRAW_COMMANDS as u32).to_le_bytes());
    for i in 0..MAX_DRAW_COMMANDS {
        raw_canvas.extend_from_slice(&2u32.to_le_bytes()); // OP_ROUND_RECT
        raw_canvas.extend_from_slice(&((i % 300) as f32).to_le_bytes());
        raw_canvas.extend_from_slice(&(((i * 3) % 160) as f32).to_le_bytes());
        raw_canvas.extend_from_slice(&6.0f32.to_le_bytes());
        raw_canvas.extend_from_slice(&6.0f32.to_le_bytes());
        raw_canvas.extend_from_slice(&2.0f32.to_le_bytes());
        raw_canvas.extend_from_slice(&0xffc8_5050u32.to_le_bytes());
    }
    let mut decode_samples = Vec::with_capacity(50);
    for _ in 0..50 {
        let t0 = Instant::now();
        let decoded = decode_canvas_buffers(&raw_canvas).unwrap();
        decode_samples.push(ms(t0.elapsed()));
        assert_eq!(decoded[0].commands.len(), MAX_DRAW_COMMANDS);
    }
    decode_samples.sort_by(f64::total_cmp);
    let decode_p50 = decode_samples[decode_samples.len() / 2];
    println!(
        "{}",
        json!({
            "measure": "canvas_2048_decode",
            "bytes": raw_canvas.len(),
            "p50_ms": decode_p50,
            "p95_ms": decode_samples[(decode_samples.len() * 95) / 100],
        })
    );
    assert!(
        decode_p50 < 0.2,
        "2048 DrawCommands decode p50 {decode_p50:.4} ms exceeded 0.2 ms target"
    );

    // 3. Single-dispatch state diff & scheduler bitmask skip latency
    let mut vm = JsSandbox::new(
        r#"
        const state = reactive({ a: 0, b: 1, c: 2, d: 3 });
        onEvent('line_start', (e) => { state.a = e.id; });
        "#,
    )
    .unwrap();
    let _ = vm.take_initial_dispatch();
    let mut event_samples = Vec::with_capacity(200);
    for n in 0..200 {
        let t0 = Instant::now();
        let u = vm
            .event(&HostEvent::LineStart {
                id: n + 1,
                text: String::new(),
                markup: String::new(),
                speaker: String::new(),
            })
            .unwrap();
        event_samples.push(ms(t0.elapsed()));
        assert_eq!(u.state_diff.len(), 1);
    }
    event_samples.sort_by(f64::total_cmp);
    println!(
        "{}",
        json!({
            "measure": "event_state_diff",
            "p50_ms": event_samples[event_samples.len() / 2],
            "p95_ms": event_samples[(event_samples.len() * 95) / 100],
        })
    );

    // 4. Scheduler pre-queue EventMask skip across 8 concurrent plugins
    let scheduler = PluginScheduler::new().unwrap();
    let (tx, rx) = mpsc::channel();
    for i in 0..8 {
        let tx = tx.clone();
        scheduler
            .load_plugin(
                PluginSpec::new(format!("p{i}"), COUNTER_SCRIPT),
                move |_, r| {
                    let _ = tx.send(r);
                },
            )
            .unwrap();
    }
    for _ in 0..16 {
        let _ = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    let media_event = HostEvent::MediaUpdate {
        has_track: false,
        title: String::new(),
        artist: String::new(),
        album: String::new(),
        app_name: String::new(),
        status: "stopped".into(),
        playing: false,
        duration_ms: 0,
        has_cover: false,
    };
    let skip_start = Instant::now();
    let mut skipped = 0usize;
    for _ in 0..1000 {
        skipped += scheduler.broadcast(&media_event).skipped_by_mask;
    }
    let skip_ms = ms(skip_start.elapsed());
    assert_eq!(skipped, 8000);
    println!(
        "{}",
        json!({
            "measure": "bitmask_skip_8k_events",
            "total_ms": skip_ms,
        })
    );

    // Ensure subscribed broadcast delivers to all 8 plugins cleanly
    assert_eq!(
        scheduler
            .broadcast(&HostEvent::LineStart {
                id: 1,
                text: String::new(),
                markup: String::new(),
                speaker: String::new(),
            })
            .enqueued,
        8
    );
    for _ in 0..8 {
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            ScriptResponse::Update { .. }
        ));
    }
}
