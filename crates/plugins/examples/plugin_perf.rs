//! Standalone, repeatable plugin costs; no application, network or filesystem API.
use nanatype_plugins::{HostEvent, JsSandbox};
use std::time::Instant;

fn main() {
    let source = r#"
        const state = reactive({ count: 0 });
        onEvent('line_start', () => {
            state.count += 1;
            drawCanvas('meter', 240, 24, (ctx) => {
                ctx.roundRect(0, 0, 240, 24, 8, [225, 230, 235, 255]);
                ctx.roundRect(0, 0, Math.min(state.count, 20) * 12, 24, 8, [60, 150, 210, 255]);
            });
        });
    "#;
    // Warm up shared module once
    drop(JsSandbox::new(source).unwrap());

    let start = Instant::now();
    let mut vm = JsSandbox::new(source).unwrap();
    let startup = start.elapsed().as_secs_f64() * 1000.0;
    let mem_bytes = vm.linear_memory_bytes();

    let mut timings = Vec::new();
    for n in 0..1100 {
        let start = Instant::now();
        vm.event(&HostEvent::LineStart {
            id: n,
            text: "台词性能测试 Plugin event".into(),
            markup: String::new(),
            speaker: String::new(),
        })
        .unwrap();
        if n >= 100 {
            timings.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    timings.sort_by(f64::total_cmp);
    println!(
        "{}",
        serde_json::json!({
            "startup_ms": startup,
            "linear_memory_bytes": mem_bytes,
            "events": timings.len(),
            "median_ms": timings[timings.len() / 2],
            "p95_ms": timings[timings.len() * 95 / 100],
            "max_ms": timings[timings.len() - 1]
        })
    );
}
