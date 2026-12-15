use nanatype_plugins::{
    DEFAULT_MEMORY_LIMIT_BYTES, DataAccess, DrawCommand, EventError, EventMask, FailureKind,
    HostEvent, JsSandbox, MAX_DATA_EVENT_BYTES, MAX_DATA_REQUESTS, MAX_DATA_RESULT_BYTES,
    MAX_DRAW_COMMANDS, MAX_LOG_LINES, MAX_MEMORY_LIMIT_BYTES, MAX_QUEUED_EVENTS,
    PluginBindingValue, PluginScalar, PluginScheduler, PluginSpec, PluginUpdate, SandboxConfig,
    ScriptResponse, classify_error, decode_canvas_buffers,
};
use serde_json::json;
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

fn line_start(id: u64) -> HostEvent {
    HostEvent::LineStart {
        id,
        text: String::new(),
        markup: String::new(),
        speaker: String::new(),
    }
}

fn custom_event(name: &str, fields: serde_json::Value) -> HostEvent {
    HostEvent::Custom {
        event_type: name.to_owned(),
        fields: fields.as_object().cloned().unwrap_or_default(),
    }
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
    let update = vm.event(&line_start(1)).unwrap();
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
        if (typeof nana.data !== 'undefined') {
            throw new Error('legacy nana.data must not exist');
        }
        if (typeof requestAnimationFrame !== 'undefined' || typeof cancelAnimationFrame !== 'undefined') {
            throw new Error('rAF must not exist');
        }
        const state = reactive({ ticks: 0, lastDt: -1 });
        setInterval(() => { state.ticks += 1; }, 16);
        onTick((info) => { state.lastDt = info.dtMs; }, 16);
        "#,
    )
    .unwrap();

    assert!(vm.subscribed_events().matches("tick"));
    let u1 = vm.event(&HostEvent::Tick { now_ms: 1000.0 }).unwrap();
    assert_eq!(
        u1.state_diff.get("lastDt"),
        Some(&Some(PluginBindingValue::Number(0.0)))
    );
    let u2 = vm
        .event(&HostEvent::Tick {
            now_ms: 9_999_999_999_999.0,
        })
        .unwrap();
    assert!(matches!(
        u2.state_diff.get("ticks"),
        Some(Some(PluginBindingValue::Number(n))) if *n >= 1.0
    ));
    assert!(matches!(
        u2.state_diff.get("lastDt"),
        Some(Some(PluginBindingValue::Number(dt))) if *dt >= 1000.0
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
fn draw_canvas_packs_all_7_opcodes_and_supports_callbackless_and_multi_canvas() {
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
        const direct = drawCanvas('direct', 120, 40);
        direct.clear();
        direct.rect(2, 4, 50, 20, '#ff0000', 6);
        "#,
    )
    .unwrap();

    let init = vm.take_initial_dispatch().unwrap();
    assert_eq!(init.update.canvases.len(), 2);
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

    let direct = &init.update.canvases[1];
    assert_eq!(direct.id, "direct");
    assert_eq!(direct.commands.len(), 2);
    assert!(matches!(
        direct.commands[0],
        DrawCommand::Clear {
            color: [0, 0, 0, 0]
        }
    ));
    assert!(matches!(
        direct.commands[1],
        DrawCommand::RoundRect {
            rect: [2.0, 4.0, 50.0, 20.0],
            radius: 6.0,
            color: [255, 0, 0, 255],
        }
    ));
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
fn event_mask_filters_all_builtin_bits_and_any_custom_never_bypasses_builtins() {
    // Subscribing to a custom event must NOT bypass built-in bit filtering.
    assert!(!EventMask::ANY_CUSTOM.matches("line_start"));
    assert!(!EventMask::ANY_CUSTOM.matches("media_update"));
    assert!(EventMask::ANY_CUSTOM.matches("ask"));
    assert!(EventMask::WILDCARD.matches("line_start"));
    assert!(EventMask::WILDCARD.matches("ask"));

    let scheduler = PluginScheduler::new().unwrap();
    let (tx, rx) = mpsc::channel();
    scheduler
        .load_plugin(
            PluginSpec::new(
                "counter",
                r#"
                const state = reactive({ count: 0, ticks: 0, expr: '' });
                onEvent('line_start', () => { state.count += 1; });
                onEvent('expression', (e) => { state.expr = e.name; });
                onEvent('ask', () => { state.count += 100; });
                onTick(() => { state.ticks += 1; }, 16);
                "#,
            ),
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

    // Unsubscribed built-in events MUST be skipped even though `ask` set ANY_CUSTOM.
    assert!(
        !scheduler
            .send_event(
                "counter",
                &HostEvent::MediaUpdate {
                    has_track: false,
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    app_name: String::new(),
                    status: "stopped".into(),
                    playing: false,
                    duration_ms: 0,
                    has_cover: false,
                },
            )
            .unwrap()
    );
    assert!(
        !scheduler
            .send_event(
                "counter",
                &HostEvent::ChatMessage {
                    platform: "twitch".into(),
                    author: "a".into(),
                    text: "hi".into(),
                },
            )
            .unwrap()
    );
    assert!(
        !scheduler
            .send_event(
                "counter",
                &HostEvent::Portrait {
                    variant: "v".into()
                }
            )
            .unwrap()
    );
    let report = scheduler.broadcast(&HostEvent::LyricLine {
        text: "l".into(),
        secondary: String::new(),
        is_interlude: false,
    });
    assert_eq!(report.enqueued, 0);
    assert_eq!(report.skipped_by_mask, 1);

    // Subscribed built-in `expression` and `line_start` events enter queue.
    assert!(
        scheduler
            .send_event(
                "counter",
                &HostEvent::Expression {
                    name: "smile".into(),
                    intensity: Some(0.8),
                },
            )
            .unwrap()
    );
    match rx.recv_timeout(Duration::from_secs(5)).unwrap().1 {
        ScriptResponse::Update { update, .. } => {
            assert_eq!(
                update.state_diff.get("expr"),
                Some(&Some(PluginBindingValue::String("smile".into())))
            );
        }
        other => panic!("expected Update, got {other:?}"),
    }

    assert!(scheduler.send_event("counter", &line_start(1)).unwrap());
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
fn circuit_breaker_discards_trapped_vm_immediately_and_isolates_faulting_package() {
    let scheduler = PluginScheduler::new().unwrap();
    let (tx_good, rx_good) = mpsc::channel();
    let (tx_bad, rx_bad) = mpsc::channel();

    scheduler
        .load_plugin(
            PluginSpec::new(
                "good",
                "const state = reactive({ n: 0 }); onEvent('line_start', () => { state.n += 1; });",
            ),
            move |_, resp| {
                let _ = tx_good.send(resp);
            },
        )
        .unwrap();

    // If the VM were ever reused across a trap, `seenBefore` would become true;
    // because trap immediately discards `slot.vm = None`, it is freshly false each time.
    let mut bad_spec = PluginSpec::new(
        "bad",
        r#"
        let poisoned = false;
        onEvent('line_start', () => {
            if (poisoned) throw new Error('reused trapped vm');
            poisoned = true;
            while (true) {}
        });
        "#,
    );
    bad_spec.circuit_breaker_threshold = Some(2);
    bad_spec.fuel_limit = Some(50_000);
    bad_spec.epoch_deadline_ticks = Some(10);

    scheduler
        .load_plugin(bad_spec, move |_, resp| {
            let _ = tx_bad.send(resp);
        })
        .unwrap();

    // Drain Ready + initial Update for both
    let _ = rx_good.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = rx_good.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = rx_bad.recv_timeout(Duration::from_secs(5)).unwrap();
    let _ = rx_bad.recv_timeout(Duration::from_secs(5)).unwrap();

    // Failure #1
    assert!(scheduler.send_event("bad", &line_start(1)).unwrap());
    match rx_bad.recv_timeout(Duration::from_secs(5)).unwrap() {
        ScriptResponse::Error {
            circuit_open: false,
            message,
        } => assert!(
            !message.contains("reused trapped vm"),
            "unexpected reused vm: {message}"
        ),
        other => panic!("expected Error, got {other:?}"),
    }
    assert!(!scheduler.is_circuit_open("bad"));

    // Failure #2 trips circuit breaker on `bad` ONLY (with fresh VM, not reused poisoned state)
    assert!(scheduler.send_event("bad", &line_start(2)).unwrap());
    match rx_bad.recv_timeout(Duration::from_secs(5)).unwrap() {
        ScriptResponse::CircuitBroken {
            failures: 2,
            reason,
        } => assert!(
            !reason.contains("reused trapped vm"),
            "trapped VM must be discarded immediately: {reason}"
        ),
        other => panic!("expected CircuitBroken, got {other:?}"),
    }
    assert!(scheduler.is_circuit_open("bad"));
    assert_eq!(
        scheduler.send_event("bad", &line_start(3)),
        Err(EventError::CircuitOpen)
    );

    // `good` package remains completely healthy
    assert!(!scheduler.is_circuit_open("good"));
    assert!(scheduler.send_event("good", &line_start(4)).unwrap());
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
fn host_data_query_serves_use_data_synchronously_and_enforces_budgets_and_logs() {
    let provider: Arc<dyn DataAccess> = Arc::new(|id: &str, query: &serde_json::Value| {
        let kind = query.get("kind").and_then(|k| k.as_str()).unwrap_or("");
        match (id, kind) {
            ("phrases", "slice") => Ok(json!(["beta"])),
            ("notes", "lines") => Ok(json!(["line1", "line2"])),
            ("strokes", "glyph") => Ok(json!({
                "strokes": [[[0, 0], [10, 10]]],
                "medians": [[[0, 0], [10, 10]]],
            })),
            ("huge", "whole") => Ok(json!("x".repeat(MAX_DATA_RESULT_BYTES + 1024))),
            ("chunk", "whole") => Ok(json!("y".repeat(35 * 1024))),
            _ => Err(format!("`{id}` is not among this plugin's declared reads")),
        }
    });

    let cfg = SandboxConfig {
        data: Some(provider),
        ..SandboxConfig::default()
    };
    let mut vm = JsSandbox::with_config(
        r#"
        const first = useData('phrases', { kind: 'slice', pointer: '/phrases', start: 1, count: 1 });
        const lines = useData('notes', { kind: 'lines', start: 0, count: 2 });
        const glyph = useData('strokes', { kind: 'glyph', char: '一' });
        const state = reactive({
            initial: first[0],
            lineCount: lines.length,
            strokeCount: glyph.strokes.length,
            err: '',
        });
        onEvent('check_errors', () => {
            try {
                useData('secret', { kind: 'whole' });
            } catch (e) {
                state.err = e.message;
            }
        });
        onEvent('check_result_budget', () => {
            useData('huge', { kind: 'whole' });
        });
        onEvent('check_turn_budget', () => {
            for (let i = 0; i < 4; i++) {
                useData('chunk', { kind: 'whole' });
            }
        });
        onEvent('check_call_budget', () => {
            for (let i = 0; i < 9; i++) {
                useData('phrases', { kind: 'slice', pointer: '/phrases', start: 0, count: 1 });
            }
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
    assert_eq!(
        init.update.state_diff.get("lineCount"),
        Some(&Some(PluginBindingValue::Number(2.0)))
    );
    assert_eq!(
        init.update.state_diff.get("strokeCount"),
        Some(&Some(PluginBindingValue::Number(1.0)))
    );

    let err_upd = vm.event(&custom_event("check_errors", json!({}))).unwrap();
    assert!(matches!(
        err_upd.state_diff.get("err"),
        Some(Some(PluginBindingValue::String(s))) if s.contains("not among this plugin's declared reads")
    ));

    let huge_err = vm
        .event(&custom_event("check_result_budget", json!({})))
        .unwrap_err()
        .to_string();
    assert!(huge_err.contains("exceeds budget"), "{huge_err}");

    let turn_err = vm
        .event(&custom_event("check_turn_budget", json!({})))
        .unwrap_err()
        .to_string();
    assert!(turn_err.contains("per-event budget"), "{turn_err}");

    let calls_err = vm
        .event(&custom_event("check_call_budget", json!({})))
        .unwrap_err()
        .to_string();
    assert!(calls_err.contains("at most 8 data queries"), "{calls_err}");

    // Log truncation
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
    let logged = log_vm
        .dispatch(&custom_event("init_logs", json!({})))
        .unwrap();
    assert_eq!(logged.logs.len(), MAX_LOG_LINES);
    assert_eq!(logged.dropped_logs, 23 - MAX_LOG_LINES as u32);
    assert_eq!(logged.logs[2].message, "a".repeat(511));
    assert_eq!(MAX_DATA_REQUESTS, 8);
    assert_eq!(MAX_DATA_EVENT_BYTES, 120 * 1024);
}

#[test]
fn idle_gc_and_queue_bounds_and_localized_command_and_state_validation() {
    let cfg = SandboxConfig {
        locale: "zh-CN".into(),
        ..SandboxConfig::default()
    };
    let mut vm = JsSandbox::with_config(
        r#"
        const state = reactive({
            items: [{ label: 'Ch1', level: 0.8 }],
            empty: [],
        });
        defineCommand('reset', () => { state.items = []; }, { 'zh-CN': '重置', 'en-US': 'Reset' });
        "#,
        cfg,
    )
    .unwrap();
    let init = vm.take_initial_dispatch().unwrap();
    let cmd = &init.update.commands.as_ref().unwrap()[0];
    assert_eq!(cmd.id, "reset");
    assert_eq!(cmd.label, "重置");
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

    // Empty object `{}` is NOT treated as a List (Lua shim removed).
    assert!(PluginBindingValue::from_json(json!({})).is_err());
    assert_eq!(
        PluginBindingValue::from_json(json!([])).unwrap(),
        PluginBindingValue::List(Vec::new())
    );
}
