//! In-process QuickJS-NG Wasmtime runtime. Only the application's pinned
//! 0-import QuickJS-NG interpreter is instantiated, never package-supplied Wasm.

use crate::{
    DEFAULT_MEMORY_LIMIT_BYTES, DataReply, DataRequest, EventMask, MAX_DATA_EVENT_BYTES,
    MAX_DATA_REQUESTS, MAX_DATA_RESULT_BYTES, MAX_MEMORY_LIMIT_BYTES, MAX_MESSAGE_BYTES,
    MAX_SCRIPT_BYTES, PluginBindingValue, PluginCommand, PluginLog, PluginUpdate,
    decode_canvas_buffers, validate_logs, validate_requests,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use wasmtime::{
    Config, Engine, Instance, InstancePre, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, Trap, TypedFunc, bail, format_err,
};

const COMPILED_VM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/quickjs-ng.cwasm"));
const PRELUDE: &str = include_str!("../runtime/__nanatype_prelude.js");

pub const DEFAULT_FUEL: u64 = 100_000_000;
pub const DEFAULT_INIT_FUEL: u64 = DEFAULT_FUEL * 5;
/// 25 ticks * 2 ms = ~50 ms per event dispatch.
pub const DEFAULT_EPOCH_DEADLINE_TICKS: u64 = 25;
/// 100 ticks * 2 ms = ~200 ms for script startup.
pub const DEFAULT_INIT_EPOCH_DEADLINE_TICKS: u64 = 100;

const INITIAL_SCRATCH: usize = 4096;
const STACK_LIMIT_BYTES: u32 = 512 * 1024;
const JS_EVAL_TYPE_GLOBAL: i32 = 0;
const JS_EVAL_FLAG_COMPILE_ONLY: i32 = 1 << 5;
const HOST_RESULT_BYTES: usize = 40;

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    /// Linear memory limit in bytes (default 8 MiB, max 16 MiB).
    pub memory_limit_bytes: usize,
    /// Fuel budget per event dispatch.
    pub fuel_limit: u64,
    /// Fuel budget for runtime initialization & top-level script evaluation.
    pub init_fuel_limit: u64,
    /// Watchdog 2 ms epoch ticks allowed per event dispatch.
    pub epoch_deadline_ticks: u64,
    /// Watchdog 2 ms epoch ticks allowed for initialization.
    pub init_epoch_deadline_ticks: u64,
    /// Host data snapshots readable synchronously via `useData(id, query?)`.
    pub snapshots: BTreeMap<String, serde_json::Value>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            memory_limit_bytes: DEFAULT_MEMORY_LIMIT_BYTES,
            fuel_limit: DEFAULT_FUEL,
            init_fuel_limit: DEFAULT_INIT_FUEL,
            epoch_deadline_ticks: DEFAULT_EPOCH_DEADLINE_TICKS,
            init_epoch_deadline_ticks: DEFAULT_INIT_EPOCH_DEADLINE_TICKS,
            snapshots: BTreeMap::new(),
        }
    }
}

/// Classification of a sandbox failure for circuit breaker decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    FuelExhausted,
    EpochTimeout,
    OutOfMemory,
    ScriptError,
    RuntimeTrap,
}

impl FailureKind {
    /// Whether this failure represents a resource/budget violation that should
    /// count toward tripping the package's circuit breaker.
    pub fn trips_circuit_breaker(self) -> bool {
        matches!(
            self,
            Self::FuelExhausted | Self::EpochTimeout | Self::OutOfMemory | Self::RuntimeTrap
        )
    }
}

/// Classify a runtime error returned by [`JsSandbox`].
pub fn classify_error(err: &wasmtime::Error) -> FailureKind {
    if let Some(trap) = err.downcast_ref::<Trap>() {
        return match trap {
            Trap::OutOfFuel => FailureKind::FuelExhausted,
            Trap::Interrupt => FailureKind::EpochTimeout,
            _ => FailureKind::RuntimeTrap,
        };
    }
    let msg = format!("{err:#}");
    let lower = msg.to_ascii_lowercase();
    if lower.contains("out of fuel") || lower.contains("fuel") {
        FailureKind::FuelExhausted
    } else if lower.contains("interrupt") || lower.contains("epoch") {
        FailureKind::EpochTimeout
    } else if lower.contains("out of memory")
        || lower.contains("memory exhausted")
        || lower.contains("allocation failed")
        || lower.contains("failed to grow memory")
        || lower.contains("memory limit")
    {
        FailureKind::OutOfMemory
    } else if lower.contains("wasm trap") || lower.contains("unreachable") {
        FailureKind::RuntimeTrap
    } else {
        FailureKind::ScriptError
    }
}

/// What one dispatch produced: incremental state diff, packed canvas draws,
/// commands, data requests, and log lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dispatch {
    pub update: PluginUpdate,
    pub requests: Vec<DataRequest>,
    pub logs: Vec<PluginLog>,
    /// Lines past the per-dispatch budget.
    pub dropped_logs: u32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct MetaEnvelope {
    #[serde(default)]
    commands: Option<Vec<PluginCommand>>,
    #[serde(default)]
    requests: Vec<DataRequest>,
    #[serde(default)]
    logs: Vec<PluginLog>,
    #[serde(default)]
    dropped_logs: u32,
}

struct Api {
    qjs_init: TypedFunc<(u32, u32), u32>,
    qjs_set_memory_limit: TypedFunc<u32, ()>,
    qjs_alloc: TypedFunc<u32, u32>,
    qjs_free: TypedFunc<u32, ()>,
    qjs_set_now_ms: TypedFunc<f64, ()>,
    qjs_eval: TypedFunc<(u32, u32, u32, i32), i32>,
    qjs_dispatch: TypedFunc<(u32, u32), i32>,
    qjs_run_gc: TypedFunc<(), ()>,
    qjs_mem_used: TypedFunc<(), u32>,
    qjs_destroy: TypedFunc<(), ()>,
}

impl Api {
    fn new(instance: &Instance, store: &mut Store<StoreLimits>) -> wasmtime::Result<Self> {
        Ok(Self {
            qjs_init: instance.get_typed_func(&mut *store, "qjs_init")?,
            qjs_set_memory_limit: instance.get_typed_func(&mut *store, "qjs_set_memory_limit")?,
            qjs_alloc: instance.get_typed_func(&mut *store, "qjs_alloc")?,
            qjs_free: instance.get_typed_func(&mut *store, "qjs_free")?,
            qjs_set_now_ms: instance.get_typed_func(&mut *store, "qjs_set_now_ms")?,
            qjs_eval: instance.get_typed_func(&mut *store, "qjs_eval")?,
            qjs_dispatch: instance.get_typed_func(&mut *store, "qjs_dispatch")?,
            qjs_run_gc: instance.get_typed_func(&mut *store, "qjs_run_gc")?,
            qjs_mem_used: instance.get_typed_func(&mut *store, "qjs_mem_used")?,
            qjs_destroy: instance.get_typed_func(&mut *store, "qjs_destroy")?,
        })
    }
}

pub(crate) struct EpochGate {
    active_calls: Mutex<usize>,
    wake: Condvar,
}

struct EpochGuard(Arc<EpochGate>);

impl EpochGuard {
    fn enter(gate: Arc<EpochGate>) -> Self {
        {
            let mut active = gate.active_calls.lock().unwrap_or_else(|e| e.into_inner());
            *active += 1;
            if *active == 1 {
                gate.wake.notify_one();
            }
        }
        Self(gate)
    }
}

impl Drop for EpochGuard {
    fn drop(&mut self) {
        let mut active = self
            .0
            .active_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *active = active.saturating_sub(1);
    }
}

struct PreInitSnapshot {
    memory: Vec<u8>,
    res_ptr: usize,
    name_ptr: u32,
    scratch_ptr: u32,
}

struct SharedRuntime {
    engine: Engine,
    instance_pre: InstancePre<StoreLimits>,
    epoch_gate: Arc<EpochGate>,
    snapshot: PreInitSnapshot,
}

fn build_pre_init_snapshot(
    engine: &Engine,
    instance_pre: &InstancePre<StoreLimits>,
) -> wasmtime::Result<PreInitSnapshot> {
    let limits = StoreLimitsBuilder::new()
        .memory_size(DEFAULT_MEMORY_LIMIT_BYTES)
        .instances(1)
        .tables(1)
        .memories(1)
        .build();
    let mut store = Store::new(engine, limits);
    store.limiter(|s| s);
    store.set_fuel(DEFAULT_INIT_FUEL)?;
    store.set_epoch_deadline(DEFAULT_INIT_EPOCH_DEADLINE_TICKS);

    let instance = instance_pre.instantiate(&mut store)?;
    if let Some(init_fn) = instance.get_func(&mut store, "_initialize") {
        init_fn.typed::<(), ()>(&store)?.call(&mut store, ())?;
    }
    let memory = instance
        .get_memory(&mut store, "memory")
        .ok_or_else(|| format_err!("missing interpreter memory"))?;
    let api = Api::new(&instance, &mut store)?;
    let js_heap_limit = DEFAULT_MEMORY_LIMIT_BYTES
        .saturating_sub(1536 * 1024)
        .max(512 * 1024) as u32;
    let res_ptr = api
        .qjs_init
        .call(&mut store, (js_heap_limit, STACK_LIMIT_BYTES))?;
    if res_ptr == 0 {
        bail!("QuickJS-NG template initialization failed");
    }
    let name_bytes = b"<plugin>\0";
    let name_ptr = api.qjs_alloc.call(&mut store, name_bytes.len() as u32)?;
    let scratch_ptr = api.qjs_alloc.call(&mut store, INITIAL_SCRATCH as u32)?;
    if name_ptr == 0 || scratch_ptr == 0 {
        bail!("QuickJS-NG template scratch allocation failed");
    }
    memory.write(&mut store, name_ptr as usize, name_bytes)?;

    let prelude_bytes = PRELUDE.as_bytes();
    let prelude_ptr = api
        .qjs_alloc
        .call(&mut store, (prelude_bytes.len() + 1) as u32)?;
    if prelude_ptr == 0 {
        bail!("QuickJS-NG prelude allocation failed");
    }
    memory.write(&mut store, prelude_ptr as usize, prelude_bytes)?;
    memory.write(&mut store, prelude_ptr as usize + prelude_bytes.len(), &[0])?;
    let rc = api.qjs_eval.call(
        &mut store,
        (
            prelude_ptr,
            prelude_bytes.len() as u32,
            name_ptr,
            JS_EVAL_TYPE_GLOBAL,
        ),
    )?;
    api.qjs_free.call(&mut store, prelude_ptr)?;
    if rc != 0 {
        bail!("QuickJS-NG prelude initialization failed");
    }
    api.qjs_run_gc.call(&mut store, ())?;

    Ok(PreInitSnapshot {
        memory: memory.data(&store).to_vec(),
        res_ptr: res_ptr as usize,
        name_ptr,
        scratch_ptr,
    })
}

fn shared_runtime() -> wasmtime::Result<&'static SharedRuntime> {
    static RUNTIME: OnceLock<std::result::Result<SharedRuntime, String>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            let build = || -> wasmtime::Result<SharedRuntime> {
                let mut config = Config::new();
                config
                    .consume_fuel(true)
                    .epoch_interruption(true)
                    .memory_reservation(0)
                    .memory_reservation_for_growth(0)
                    .memory_guard_size(0);
                let engine = Engine::new(&config)?;
                let module = fixed_module(&engine)?;
                if module.imports().len() != 0 {
                    bail!("pinned QuickJS-NG module must have 0 imports");
                }
                let linker = Linker::<StoreLimits>::new(&engine);
                let instance_pre = linker.instantiate_pre(&module)?;
                let snapshot = build_pre_init_snapshot(&engine, &instance_pre)?;
                let epoch_gate = Arc::new(EpochGate {
                    active_calls: Mutex::new(0),
                    wake: Condvar::new(),
                });
                let clock = engine.clone();
                let gate = epoch_gate.clone();
                std::thread::Builder::new()
                    .name("plugin-epoch-watchdog".into())
                    .spawn(move || {
                        loop {
                            let mut active =
                                gate.active_calls.lock().unwrap_or_else(|e| e.into_inner());
                            while *active == 0 {
                                active = gate.wake.wait(active).unwrap_or_else(|e| e.into_inner());
                            }
                            let (next, _) = gate
                                .wake
                                .wait_timeout(active, Duration::from_millis(2))
                                .unwrap_or_else(|e| e.into_inner());
                            let tick = *next > 0;
                            drop(next);
                            if tick {
                                clock.increment_epoch();
                            }
                        }
                    })?;
                Ok(SharedRuntime {
                    engine,
                    instance_pre,
                    epoch_gate,
                    snapshot,
                })
            };
            build().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| format_err!("{e}"))
}

#[allow(unsafe_code)]
fn fixed_module(engine: &Engine) -> wasmtime::Result<Module> {
    // SAFETY: bytes are embedded directly from this crate's build.rs, which
    // verifies the pinned Wasm SHA-256 and compiles it for TARGET using the
    // locked Wasmtime version and matching Config settings. No filesystem
    // cache, package data, or plugin input reaches this API.
    unsafe { Module::deserialize(engine, COMPILED_VM) }
}

fn host_now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Isolated QuickJS-NG sandbox backed by a single Wasmtime `Store`.
pub struct JsSandbox {
    store: Store<StoreLimits>,
    memory: Memory,
    api: Api,
    config: SandboxConfig,
    res_ptr: usize,
    name_ptr: u32,
    scratch_ptr: u32,
    scratch_cap: usize,
    epoch_gate: Arc<EpochGate>,
    subscribed_events: EventMask,
    pending_tokens: BTreeSet<u32>,
    initial_dispatch: Option<Dispatch>,
}

impl JsSandbox {
    /// Instantiate a QuickJS-NG sandbox with default 8 MiB memory cap and evaluate `source`.
    pub fn new(source: &str) -> wasmtime::Result<Self> {
        Self::with_config(source, SandboxConfig::default())
    }

    /// Instantiate a QuickJS-NG sandbox with explicit [`SandboxConfig`].
    pub fn with_config(source: &str, config: SandboxConfig) -> wasmtime::Result<Self> {
        Self::create(source, config, true)
    }

    /// Compile JS syntax with the pinned QuickJS-NG parser without executing it.
    pub fn check_source(source: &str) -> wasmtime::Result<()> {
        Self::create(source, SandboxConfig::default(), false).map(|_| ())
    }

    fn create(source: &str, mut config: SandboxConfig, execute: bool) -> wasmtime::Result<Self> {
        if source.len() > MAX_SCRIPT_BYTES {
            bail!("plugin source exceeds {} byte budget", MAX_SCRIPT_BYTES);
        }
        if config.memory_limit_bytes > MAX_MEMORY_LIMIT_BYTES {
            bail!(
                "plugin memory limit {} exceeds maximum {} bytes",
                config.memory_limit_bytes,
                MAX_MEMORY_LIMIT_BYTES
            );
        }
        config.memory_limit_bytes = config.memory_limit_bytes.max(2 * 1024 * 1024);

        let runtime = shared_runtime()?;
        let _epoch = EpochGuard::enter(runtime.epoch_gate.clone());
        let limits = StoreLimitsBuilder::new()
            .memory_size(config.memory_limit_bytes)
            .instances(1)
            .tables(1)
            .memories(1)
            .build();
        let mut store = Store::new(&runtime.engine, limits);
        store.limiter(|s| s);
        store.set_fuel(config.init_fuel_limit)?;
        store.set_epoch_deadline(config.init_epoch_deadline_ticks);

        let instance = runtime.instance_pre.instantiate(&mut store)?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| format_err!("missing interpreter memory"))?;
        let api = Api::new(&instance, &mut store)?;

        let js_heap_limit = config
            .memory_limit_bytes
            .saturating_sub(1536 * 1024)
            .max(512 * 1024) as u32;

        let (res_ptr, name_ptr, scratch_ptr) = if execute {
            // Fast path (< 1 ms): restore clean pre-initialized QuickJS-NG + prelude snapshot.
            let snap = &runtime.snapshot;
            let current_pages = memory.size(&store);
            let target_pages = (snap.memory.len() / 65536) as u64;
            if target_pages > current_pages {
                memory.grow(&mut store, target_pages - current_pages)?;
            }
            memory.write(&mut store, 0, &snap.memory)?;
            api.qjs_set_memory_limit.call(&mut store, js_heap_limit)?;
            api.qjs_set_now_ms.call(&mut store, host_now_ms())?;
            (snap.res_ptr, snap.name_ptr, snap.scratch_ptr)
        } else {
            if let Some(init_fn) = instance.get_func(&mut store, "_initialize") {
                init_fn.typed::<(), ()>(&store)?.call(&mut store, ())?;
            }
            let res_ptr = api
                .qjs_init
                .call(&mut store, (js_heap_limit, STACK_LIMIT_BYTES))?;
            if res_ptr == 0 {
                bail!("QuickJS-NG initialization failed (out of memory)");
            }
            let name_bytes = b"<plugin>\0";
            let name_ptr = api.qjs_alloc.call(&mut store, name_bytes.len() as u32)?;
            let scratch_ptr = api.qjs_alloc.call(&mut store, INITIAL_SCRATCH as u32)?;
            if name_ptr == 0 || scratch_ptr == 0 {
                bail!("QuickJS-NG scratch allocation failed (out of memory)");
            }
            memory.write(&mut store, name_ptr as usize, name_bytes)?;
            (res_ptr as usize, name_ptr, scratch_ptr)
        };

        let mut vm = Self {
            store,
            memory,
            api,
            config,
            res_ptr,
            name_ptr,
            scratch_ptr,
            scratch_cap: INITIAL_SCRATCH,
            epoch_gate: runtime.epoch_gate.clone(),
            subscribed_events: EventMask::NONE,
            pending_tokens: BTreeSet::new(),
            initial_dispatch: None,
        };

        if !execute {
            vm.eval_cstr(
                source.as_bytes(),
                JS_EVAL_TYPE_GLOBAL | JS_EVAL_FLAG_COMPILE_ONLY,
            )?;
            return Ok(vm);
        }

        if !vm.config.snapshots.is_empty() {
            let snap_event = serde_json::json!({
                "type": "__init_snapshots",
                "snapshots": vm.config.snapshots,
                "now_ms": host_now_ms(),
            });
            let bytes = serde_json::to_vec(&snap_event)?;
            if bytes.len() > MAX_MESSAGE_BYTES {
                bail!("initial data snapshots exceed budget");
            }
            vm.dispatch_raw(&bytes)?;
        }

        vm.eval_cstr(source.as_bytes(), JS_EVAL_TYPE_GLOBAL)?;
        let initial = vm.read_host_result()?;
        vm.initial_dispatch = Some(initial);
        Ok(vm)
    }

    /// Take the initial [`Dispatch`] produced during top-level script setup (if any).
    pub fn take_initial_dispatch(&mut self) -> Option<Dispatch> {
        self.initial_dispatch.take()
    }

    /// Subscribed event bitmask registered by `onEvent`, `onTick`, and `defineCommand`.
    pub fn subscribed_events(&self) -> EventMask {
        self.subscribed_events
    }

    /// Current Wasmtime linear memory size in bytes.
    pub fn linear_memory_bytes(&self) -> usize {
        self.memory.data_size(&self.store)
    }

    /// Current QuickJS-NG allocated JS heap bytes.
    pub fn js_heap_bytes(&mut self) -> wasmtime::Result<usize> {
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store.set_fuel(self.config.fuel_limit)?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        Ok(self.api.qjs_mem_used.call(&mut self.store, ())? as usize)
    }

    /// Trigger QuickJS-NG cycle-collecting GC (`JS_RunGC`) during idle periods.
    pub fn run_gc(&mut self) -> wasmtime::Result<()> {
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store.set_fuel(self.config.fuel_limit)?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        self.api.qjs_run_gc.call(&mut self.store, ())?;
        Ok(())
    }

    /// Dispatch a host event and return only the [`PluginUpdate`].
    pub fn event(&mut self, event: &serde_json::Value) -> wasmtime::Result<PluginUpdate> {
        self.dispatch(event).map(|d| d.update)
    }

    /// Dispatch a host event. `data` events come from [`Self::deliver`] only.
    pub fn dispatch(&mut self, event: &serde_json::Value) -> wasmtime::Result<Dispatch> {
        let ty = event.get("type").and_then(|t| t.as_str());
        if ty == Some("data") {
            bail!("data events are delivered by the host only");
        }
        if ty != Some("tick") {
            self.pending_tokens.clear();
        }
        self.run_event(event)
    }

    /// Deliver answers to outstanding data requests as a `data` event.
    pub fn deliver(&mut self, results: &[DataReply]) -> wasmtime::Result<Dispatch> {
        let mut total = 0;
        for reply in results {
            if !self.pending_tokens.remove(&reply.token) {
                bail!("data answer for an unknown request");
            }
            let len = serde_json::to_vec(reply)?.len();
            total += len;
            if len > MAX_DATA_RESULT_BYTES + 256 || total > MAX_DATA_EVENT_BYTES {
                bail!("data answers exceed budget");
            }
        }
        self.run_event(&serde_json::json!({ "type": "data", "results": results }))
    }

    fn run_event(&mut self, event: &serde_json::Value) -> wasmtime::Result<Dispatch> {
        let now = host_now_ms();
        let mut payload = event.clone();
        if let Some(obj) = payload.as_object_mut()
            && !obj.contains_key("now_ms")
        {
            obj.insert("now_ms".into(), serde_json::json!(now));
        }
        let bytes = serde_json::to_vec(&payload)?;
        if bytes.len() > MAX_MESSAGE_BYTES {
            bail!("event exceeds size budget");
        }
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store.set_fuel(self.config.fuel_limit)?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        self.api.qjs_set_now_ms.call(&mut self.store, now)?;
        self.dispatch_raw(&bytes)?;
        self.read_host_result()
    }

    fn write_scratch_nul(&mut self, bytes: &[u8]) -> wasmtime::Result<(u32, u32)> {
        let needed = bytes.len() + 1;
        if needed > MAX_MESSAGE_BYTES + 1 {
            bail!("input payload exceeds {} byte budget", MAX_MESSAGE_BYTES);
        }
        if needed > self.scratch_cap {
            let new_cap = needed.next_power_of_two().min(MAX_MESSAGE_BYTES + 1);
            let new_ptr = self.api.qjs_alloc.call(&mut self.store, new_cap as u32)?;
            if new_ptr == 0 {
                bail!("QuickJS-NG scratch allocation failed (out of memory)");
            }
            self.api.qjs_free.call(&mut self.store, self.scratch_ptr)?;
            self.scratch_ptr = new_ptr;
            self.scratch_cap = new_cap;
        }
        self.memory
            .write(&mut self.store, self.scratch_ptr as usize, bytes)?;
        self.memory.write(
            &mut self.store,
            self.scratch_ptr as usize + bytes.len(),
            &[0],
        )?;
        Ok((self.scratch_ptr, bytes.len() as u32))
    }

    fn eval_cstr(&mut self, code: &[u8], flags: i32) -> wasmtime::Result<()> {
        let (ptr, len) = self.write_scratch_nul(code)?;
        let rc = self
            .api
            .qjs_eval
            .call(&mut self.store, (ptr, len, self.name_ptr, flags))?;
        if rc != 0 {
            let err = self.read_last_error()?;
            bail!("JS error: {err}");
        }
        Ok(())
    }

    fn dispatch_raw(&mut self, json_bytes: &[u8]) -> wasmtime::Result<()> {
        let (ptr, len) = self.write_scratch_nul(json_bytes)?;
        let rc = self.api.qjs_dispatch.call(&mut self.store, (ptr, len))?;
        if rc != 0 {
            let err = self.read_last_error()?;
            bail!("JS dispatch error: {err}");
        }
        Ok(())
    }

    fn read_header(&self) -> wasmtime::Result<[u32; 10]> {
        let mut raw = [0u8; HOST_RESULT_BYTES];
        self.memory.read(&self.store, self.res_ptr, &mut raw)?;
        let mut words = [0u32; 10];
        for (i, chunk) in raw.as_chunks::<4>().0.iter().enumerate() {
            words[i] = u32::from_le_bytes(*chunk);
        }
        Ok(words)
    }

    fn read_last_error(&self) -> wasmtime::Result<String> {
        let [_, _, _, _, _, _, err_ptr, err_len, _, _] = self.read_header()?;
        if err_ptr == 0 || err_len == 0 {
            return Ok("unknown QuickJS-NG error".into());
        }
        let len = (err_len as usize).min(4096);
        let mut buf = vec![0u8; len];
        self.memory.read(&self.store, err_ptr as usize, &mut buf)?;
        Ok(String::from_utf8_lossy(&buf).into_owned())
    }

    fn read_host_result(&mut self) -> wasmtime::Result<Dispatch> {
        let [
            diff_ptr,
            diff_len,
            canvas_ptr,
            canvas_len,
            meta_ptr,
            meta_len,
            _err_ptr,
            _err_len,
            mask_lo,
            mask_hi,
        ] = self.read_header()?;

        let subscribed_events = EventMask::from_parts(mask_lo, mask_hi);
        self.subscribed_events = subscribed_events;

        // 1. State diff read in 1 memory.read(ptr, len)
        let mut state_diff = BTreeMap::new();
        if diff_len > 0 {
            let len = diff_len as usize;
            if len > MAX_MESSAGE_BYTES {
                bail!(
                    "plugin state diff exceeds {} byte budget",
                    MAX_MESSAGE_BYTES
                );
            }
            let mut buf = vec![0u8; len];
            self.memory.read(&self.store, diff_ptr as usize, &mut buf)?;
            let raw: BTreeMap<String, serde_json::Value> = serde_json::from_slice(&buf)?;
            for (k, v) in raw {
                if v.is_null() {
                    state_diff.insert(k, None);
                } else {
                    let parsed =
                        PluginBindingValue::from_json(v).map_err(|e| format_err!("{e}"))?;
                    state_diff.insert(k, Some(parsed));
                }
            }
        }

        // 2. Packed binary DrawCommand canvas buffers read in 1 memory.read(ptr, len)
        let canvases = if canvas_len > 0 {
            let len = canvas_len as usize;
            if len > MAX_MESSAGE_BYTES {
                bail!(
                    "plugin canvas buffer exceeds {} byte budget",
                    MAX_MESSAGE_BYTES
                );
            }
            let mut buf = vec![0u8; len];
            self.memory
                .read(&self.store, canvas_ptr as usize, &mut buf)?;
            decode_canvas_buffers(&buf).map_err(|e| format_err!("{e}"))?
        } else {
            Vec::new()
        };

        // 3. Meta (commands, data requests, logs) read in 1 memory.read(ptr, len)
        let meta = if meta_len > 0 {
            let len = meta_len as usize;
            if len > MAX_MESSAGE_BYTES {
                bail!("plugin meta exceeds {} byte budget", MAX_MESSAGE_BYTES);
            }
            let mut buf = vec![0u8; len];
            self.memory.read(&self.store, meta_ptr as usize, &mut buf)?;
            serde_json::from_slice::<MetaEnvelope>(&buf)?
        } else {
            MetaEnvelope::default()
        };

        let update = PluginUpdate {
            state_diff,
            canvases,
            commands: meta.commands,
            subscribed_events,
        };
        update.validate().map_err(|e| format_err!("{e}"))?;
        validate_requests(&meta.requests).map_err(|e| format_err!("{e}"))?;
        validate_logs(&meta.logs).map_err(|e| format_err!("{e}"))?;

        self.pending_tokens
            .extend(meta.requests.iter().map(|r| r.token));
        if self.pending_tokens.len() > MAX_DATA_REQUESTS {
            bail!("too many pending data requests");
        }

        Ok(Dispatch {
            update,
            requests: meta.requests,
            logs: meta.logs,
            dropped_logs: meta.dropped_logs,
        })
    }
}

impl Drop for JsSandbox {
    fn drop(&mut self) {
        let _ = self.store.set_fuel(1_000_000);
        self.store.set_epoch_deadline(100);
        let _ = self.api.qjs_destroy.call(&mut self.store, ());
    }
}
