use nanatype_plugins::{
    DEFAULT_MEMORY_LIMIT_BYTES, DataAnswer, DataReply, DataRequest, DrawCommand, EventError,
    FailureKind, JsSandbox, MAX_DATA_EVENT_BYTES, MAX_DATA_REQUESTS, MAX_DATA_RESULT_BYTES,
    MAX_DRAW_COMMANDS, MAX_LOG_LINES, MAX_MEMORY_LIMIT_BYTES, MAX_QUEUED_EVENTS,
    PluginBindingValue, PluginScalar, PluginScheduler, PluginSpec, PluginUpdate, SandboxConfig,
    ScriptResponse, bound_replies, classify_error, decode_canvas_buffers, validate_requests,
};
use serde_json::json;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

fn no_data() -> DataAnswer {
    Arc::new(|r| DataReply::error(r.token, "no data"))
}

#[test]
fn reactive_state_diff_microtask_coalesces_only_dirty_keys() {
    let mut vm = JsSandbox::new(
        r#"
        const state = reactive({ count: 0, label: 'Ready', untouched: 'stay' });
        const doubled = computed(() => state.count * 2);
        exportBinding('doubled', doubled);
        onEvent('line_start', (e) => {
            for (let i = 0; i < 10; i++) {
                state.count += 1;
            }
            Promise.resolve().then(() => {
                state.count += 5;
            });
        });
        "#,
    )
    .unwrap();

    let init = vm.take_initial_dispatch().unwrap();
    assert_eq!(
        init.update.state_diff.get("count"),
        Some(&Some(PluginBindingValue::Number(0.0)))
    );
    assert_eq!(
        init.update.state_diff.get("untouched"),
        Some(&Some(PluginBindingValue::String("stay".into())))
    );
    assert_eq!(
        init.update.state_diff.get("doubled"),
        Some(&Some(PluginBindingValue::Number(0.0)))
    );

    // Mutate count across synchronous loop + microtask; untouched must NOT appear in diff.
    let update = vm.event(&json!({ "type": "line_start" })).unwrap();
    assert_eq!(
        update.state_diff.get("count"),
        Some(&Some(PluginBindingValue::Number(15.0)))
    );
    assert_eq!(
        update.state_diff.get("doubled"),
        Some(&Some(PluginBindingValue::Number(30.0)))
    );
    assert!(!update.state_diff.contains_key("untouched"));
    assert!(!update.state_diff.contains_key("label"));
}

#[test]
fn no_ambient_authority_or_raf_and_timers_are_clamped_to_1hz() {
    let mut vm = JsSandbox::new(
        r#"
        if (typeof io !== 'undefined' || typeof os !== 'undefined' || typeof require !== 'undefined') {
            throw new Error('unexpected ambient module');
        }
        if (typeof process !== 'undefined' || typeof fetch !== 'undefined' || typeof WebSocket !== 'undefined') {
            throw new Error('unexpected network/process API');
        }
        if (typeof requestAnimationFrame !== 'undefined' || typeof cancelAnimationFrame !== 'undefined') {
            throw new Error('rAF must not exist');
        }
        const state = reactive({ ticks: 0 });
        setInterval(() => { state.ticks += 1; }, 16);
        "#,
    )
    .unwrap();

    assert!(vm.subscribed_events().matches("tick"));
    let u1 = vm
        .event(&json!({ "type": "tick", "now_ms": 1000.0 }))
        .unwrap();
    // Registered at t=host_now_ms, clamped >= 1000 ms; first tick before +1000 ms doesn't fire yet,
    // or fires once >= 1000 ms elapsed:
    let _ = u1;
    let u2 = vm
        .event(&json!({ "type": "tick", "now_ms": 9_999_999_999_999.0 }))
        .unwrap();
    assert!(matches!(
        u2.state_diff.get("ticks"),
        Some(Some(PluginBindingValue::Number(n))) if *n >= 1.0
    ));
}

#[test]
fn baseline_memory_is_small_and_8_mib_hard_cap_enforces_oom() {
    let vm = JsSandbox::new("const state = reactive({ ok: true });").unwrap();
    let mem = vm.linear_memory_bytes();
    assert!(
        (1024 * 1024..=2 * 1024 * 1024).contains(&mem),
        "baseline linear memory should be ~1-2 MiB, got {mem} bytes"
    );

    // Exceeding the 8 MiB default memory cap fails cleanly.
    let err = JsSandbox::new(
        r#"
        const junk = [];
        for (let i = 0; i < 64; i++) {
            junk.push(new Uint8Array(512 * 1024));
        }
        "#,
    )
    .err()
    .expect("8 MiB cap must reject >8 MiB allocation");
    assert_eq!(classify_error(&err), FailureKind::OutOfMemory, "{err:#}");

    // Configurable up to 16 MiB when declared; >16 MiB is rejected.
    let ok_16 = SandboxConfig {
        memory_limit_bytes: MAX_MEMORY_LIMIT_BYTES,
        init_fuel_limit: 500_000_000,
        ..SandboxConfig::default()
    };
    let vm16 = JsSandbox::with_config(
        "const bufs = []; for (let i = 0; i < 7; i++) bufs.push(new Uint8Array(1024 * 1024)); const state = reactive({ chunks: bufs.length });",
        ok_16,
    )
    .unwrap();
    assert!(vm16.linear_memory_bytes() > DEFAULT_MEMORY_LIMIT_BYTES);
    assert!(vm16.linear_memory_bytes() <= MAX_MEMORY_LIMIT_BYTES);

    let over_16 = SandboxConfig {
        memory_limit_bytes: MAX_MEMORY_LIMIT_BYTES + 65536,
        ..SandboxConfig::default()
    };
    assert!(JsSandbox::with_config("const x = 1;", over_16).is_err());
    assert_eq!(DEFAULT_MEMORY_LIMIT_BYTES, 8 * 1024 * 1024);
}

#[test]
fn epoch_watchdog_interrupts_endless_loop_and_fuel_limits_work() {
    // High fuel, short epoch deadline: proves the 2 ms Epoch watchdog thread fires Interrupt.
    let epoch_cfg = SandboxConfig {
        init_fuel_limit: 10_000_000_000,
        init_epoch_deadline_ticks: 6, // ~12 ms
        ..SandboxConfig::default()
    };
    let err = JsSandbox::with_config("while (true) {}", epoch_cfg)
        .err()
        .expect("infinite loop must be interrupted by epoch watchdog");
    assert_eq!(classify_error(&err), FailureKind::EpochTimeout, "{err:#}");

    // Low fuel, wide epoch deadline: proves fuel limit also traps.
    let fuel_cfg = SandboxConfig {
        init_fuel_limit: 50_000,
        init_epoch_deadline_ticks: 5000,
        ..SandboxConfig::default()
    };
    let err = JsSandbox::with_config("while (true) {}", fuel_cfg)
        .err()
        .expect("infinite loop must exhaust fuel");
    assert_eq!(classify_error(&err), FailureKind::FuelExhausted, "{err:#}");
}

#[test]
fn check_source_parses_syntax_without_executing_runtime_code() {
    // Endless loop is valid syntax so check_source accepts it without spinning.
    assert!(JsSandbox::check_source("while (true) {}").is_ok());
    assert!(JsSandbox::check_source("const x = ( ;").is_err());
}

#[test]
fn draw_canvas_packs_all_7_opcodes_in_one_binary_read() {
    let mut vm = JsSandbox::new(
        r#"
        drawCanvas('chart', 320, 180, (ctx) => {
            ctx.clear([10, 20, 30, 255]);
            ctx.rect(0, 0, 100, 20, '#3c96d2');
            ctx.roundRect(10, 25, 120, 30, 8, [255, 255, 255, 200]);
            ctx.circle(160, 90, 24, [255, 128, 0, 255]);
            ctx.line(0, 0, 320, 180, [0, 255, 128, 255], 2.5);
            ctx.polyline([[0, 10], [20, 40], [60, 15]], [200, 100, 255, 255], 2, true);
            ctx.text(12, 160, '你好 Nana', [240, 240, 240, 255], 14);
        });
        "#,
    )
    .unwrap();

    let init = vm.take_initial_dispatch().unwrap();
    assert_eq!(init.update.canvases.len(), 1);
    let canvas = &init.update.canvases[0];
    assert_eq!(canvas.id, "chart");
    assert_eq!((canvas.width, canvas.height), (320.0, 180.0));
    assert_eq!(canvas.commands.len(), 7);
    assert!(matches!(
        canvas.commands[0],
        DrawCommand::Clear {
            color: [10, 20, 30, 255]
        }
    ));
    assert!(matches!(
        canvas.commands[1],
        DrawCommand::Rect {
            color: [0x3c, 0x96, 0xd2, 255],
            ..
        }
    ));
    assert!(
        matches!(canvas.commands[2], DrawCommand::RoundRect { radius, .. } if (radius - 8.0).abs() < 1e-5)
    );
    assert!(matches!(
        canvas.commands[3],
        DrawCommand::Circle {
            center: [160.0, 90.0],
            radius: 24.0,
            ..
        }
    ));
    assert!(matches!(
        canvas.commands[4],
        DrawCommand::Line { width: 2.5, .. }
    ));
    assert!(
        matches!(&canvas.commands[5], DrawCommand::Polyline { points, closed: true, .. } if points.len() == 3)
    );
    assert!(
        matches!(&canvas.commands[6], DrawCommand::Text { text, size: 14.0, .. } if text == "你好 Nana")
    );
}

#[test]
fn canvas_binary_decoder_rejects_corrupt_and_oversized_buffers() {
    assert!(decode_canvas_buffers(b"BAD!").is_err());
    assert!(decode_canvas_buffers(&[0x4e, 0x41, 0x43, 0x4e]).is_err());

    let over_script = format!(
        "drawCanvas('c', 100, 100, (ctx) => {{ for (let i = 0; i < {}; i++) ctx.rect(0, 0, 1, 1, [1,2,3,4]); }});",
        MAX_DRAW_COMMANDS + 1
    );
    assert!(JsSandbox::new(&over_script).is_err());
}

#[test]
fn event_mask_skips_unsubscribed_events_before_queue_and_1hz_tick_clamps() {
    let scheduler = PluginScheduler::new().unwrap();
    let (tx, rx) = mpsc::channel();
    scheduler
        .load_plugin(
            PluginSpec::new(
                "counter",
                r#"
                const state = reactive({ count: 0, ticks: 0 });
                onEvent('line_start', () => { state.count += 1; });
                onTick(() => { state.ticks += 1; }, 16);
                "#,
            ),
            no_data(),
            move |generation, resp| {
                let _ = tx.send((generation, resp));
            },
        )
        .unwrap();

    // Wait for Ready + initial Update
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap().1,
        ScriptResponse::Ready { .. }
    ));
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap().1,
        ScriptResponse::Update { .. }
    ));

    // Unsubscribed events MUST be skipped before entering the scheduler queue.
    assert!(
        !scheduler
            .send_event("counter", json!({ "type": "media_update" }))
            .unwrap(),
    );
    assert!(
        !scheduler
            .send_event("counter", json!({ "type": "chat_message" }))
            .unwrap(),
    );
    let report = scheduler.broadcast(json!({ "type": "lyric_line" }));
    assert_eq!(report.enqueued, 0);
    assert_eq!(report.skipped_by_mask, 1);

    // Subscribed event enters queue and updates state.
    assert!(
        scheduler
            .send_event("counter", json!({ "type": "line_start" }))
            .unwrap(),
    );
    match rx.recv_timeout(Duration::from_secs(5)).unwrap().1 {
        ScriptResponse::Update { update, .. } => {
            assert_eq!(
                update.state_diff.get("count"),
                Some(&Some(PluginBindingValue::Number(1.0)))
            );
        }
        other => panic!("expected Update, got {other:?}"),
    }

    // First 1 Hz tick succeeds; immediate second tick within <1000 ms is skipped pre-queue.
    assert_eq!(scheduler.tick().enqueued, 1);
    assert_eq!(scheduler.tick().skipped_by_mask, 1);
}

#[test]
fn circuit_breaker_unloads_only_faulting_package_store() {
    let scheduler = PluginScheduler::new().unwrap();
    let (tx_good, rx_good) = mpsc::channel();
    let (tx_bad, rx_bad) = mpsc::channel();

    scheduler
        .load_plugin(
            PluginSpec::new(
                "good",
                "const state = reactive({ n: 0 }); onEvent('line_start', () => { state.n += 1; });",
            ),
            no_data(),
            move |_, resp| {
                let _ = tx_good.send(resp);
            },
        )
        .unwrap();

    let mut bad_spec = PluginSpec::new("bad", "onEvent('line_start', () => { while (true) {} });");
    bad_spec.circuit_breaker_threshold = Some(2);
    bad_spec.fuel_limit = Some(50_000);
    bad_spec.epoch_deadline_ticks = Some(10);

    scheduler
        .load_plugin(bad_spec, no_data(), move |_, resp| {
            let _ = tx_bad.send(resp);
        })
        .unwrap();

    // Drain Ready + initial Update for both
    let _ = rx_good.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = rx_good.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = rx_bad.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = rx_bad.recv_timeout(Duration::from_secs(5)).unwrap();

    // Failure #1
    assert!(
        scheduler
            .send_event("bad", json!({ "type": "line_start" }))
            .unwrap()
    );
    assert!(matches!(
        rx_bad.recv_timeout(Duration::from_secs(5)).unwrap(),
        ScriptResponse::Error {
            circuit_open: false,
            ..
        }
    ));
    assert!(!scheduler.is_circuit_open("bad"));

    // Failure #2 trips circuit breaker on `bad` ONLY
    assert!(
        scheduler
            .send_event("bad", json!({ "type": "line_start" }))
            .unwrap()
    );
    assert!(matches!(
        rx_bad.recv_timeout(Duration::from_secs(5)).unwrap(),
        ScriptResponse::CircuitBroken { failures: 2, .. }
    ));
    assert!(scheduler.is_circuit_open("bad"));
    assert_eq!(
        scheduler.send_event("bad", json!({ "type": "line_start" })),
        Err(EventError::CircuitOpen)
    );

    // `good` package remains completely healthy
    assert!(!scheduler.is_circuit_open("good"));
    assert!(
        scheduler
            .send_event("good", json!({ "type": "line_start" }))
            .unwrap()
    );
    match rx_good.recv_timeout(Duration::from_secs(5)).unwrap() {
        ScriptResponse::Update { update, .. } => {
            assert_eq!(
                update.state_diff.get("n"),
                Some(&Some(PluginBindingValue::Number(1.0)))
            );
        }
        other => panic!("good plugin should still run, got {other:?}"),
    }
}

#[test]
fn use_data_snapshot_and_async_data_requests_and_logs_work_within_budgets() {
    let mut cfg = SandboxConfig::default();
    cfg.snapshots.insert(
        "phrases".into(),
        json!({ "phrases": ["alpha", "beta", "gamma"] }),
    );
    let mut vm = JsSandbox::with_config(
        r#"
        const first = useData('phrases', { kind: 'slice', pointer: '/phrases', start: 1, count: 1 });
        const state = reactive({ initial: first[0], asyncVal: 'pending' });
        let reqTok = null;
        onEvent('ask', (e) => {
            for (let i = 0; i < e.count; i++) {
                reqTok = nana.data.request('words', { kind: 'whole' });
            }
        });
        onEvent('data', (e) => {
            state.asyncVal = e.results.map(r => r.error || r.value).join(',');
        });
        "#,
        cfg,
    )
    .unwrap();

    let init = vm.take_initial_dispatch().unwrap();
    assert_eq!(
        init.update.state_diff.get("initial"),
        Some(&Some(PluginBindingValue::String("beta".into())))
    );

    let asked = vm.dispatch(&json!({ "type": "ask", "count": 2 })).unwrap();
    assert_eq!(asked.requests.len(), 2);
    let delivered = vm
        .deliver(&[
            DataReply {
                token: asked.requests[0].token,
                value: Some(json!("hello")),
                error: None,
            },
            DataReply::error(asked.requests[1].token, "denied"),
        ])
        .unwrap();
    assert_eq!(
        delivered.update.state_diff.get("asyncVal"),
        Some(&Some(PluginBindingValue::String("hello,denied".into())))
    );
    assert!(
        vm.deliver(&[DataReply::error(asked.requests[0].token, "dup")])
            .is_err()
    );

    // Request budget + log truncation
    let mut log_vm = JsSandbox::new(
        r#"
        onEvent('init_logs', () => {
            nana.log('info', 'started');
            nana.log('warn', 7);
            nana.log('error', 'a'.repeat(511) + '字字');
            for (let i = 1; i <= 20; i++) console.debug(i);
        });
        "#,
    )
    .unwrap();
    let logged = log_vm.dispatch(&json!({ "type": "init_logs" })).unwrap();
    assert_eq!(logged.logs.len(), MAX_LOG_LINES);
    assert_eq!(logged.dropped_logs, 23 - MAX_LOG_LINES as u32);
    assert_eq!(logged.logs[2].message, "a".repeat(511));

    // Bound replies helper + validate_requests
    let req = |id: &str, query: serde_json::Value| DataRequest {
        token: 1,
        id: id.into(),
        query,
    };
    assert!(validate_requests(&[req("words", json!({"kind": "whole"}))]).is_ok());
    assert!(validate_requests(&[req("", json!({}))]).is_err());
    let huge = DataReply {
        token: 1,
        value: Some(json!("x".repeat(MAX_DATA_RESULT_BYTES + 1024))),
        error: None,
    };
    let bounded = bound_replies(vec![huge]);
    assert!(bounded[0].value.is_none() && bounded[0].error.is_some());
    assert_eq!(MAX_DATA_REQUESTS, 8);
    assert_eq!(MAX_DATA_EVENT_BYTES, 120 * 1024);
}

#[test]
fn idle_gc_and_queue_bounds_and_state_validation() {
    let mut vm = JsSandbox::new(
        r#"
        const state = reactive({
            items: [{ label: 'Ch1', level: 0.8 }],
            empty: [],
        });
        defineCommand('reset', () => { state.items = []; }, 'Reset counter');
        "#,
    )
    .unwrap();
    let init = vm.take_initial_dispatch().unwrap();
    assert_eq!(init.update.commands.as_ref().unwrap()[0].id, "reset");
    assert!(matches!(
        init.update.state_diff.get("items"),
        Some(Some(PluginBindingValue::List(rows))) if rows.len() == 1 && rows[0].get("label") == Some(&PluginScalar::String("Ch1".into()))
    ));
    vm.run_gc().unwrap();
    let _ = PluginUpdate::default();
    assert_eq!(MAX_QUEUED_EVENTS, 32);

    // Invalid state key is rejected
    assert!(
        JsSandbox::new("exportBinding('BAD..KEY', 1);")
            .err()
            .unwrap()
            .to_string()
            .contains("invalid plugin state key")
    );
}
