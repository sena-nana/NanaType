//! In-process QuickJS-NG Wasmtime runtime. Only the application's pinned
//! QuickJS-NG interpreter (importing only `nanatype::host_data_query`) is
//! instantiated, never package-supplied Wasm.

use crate::{
    DEFAULT_MEMORY_LIMIT_BYTES, DataAccess, EventMask, HostEvent, MAX_DATA_EVENT_BYTES,
    MAX_DATA_QUERY_BYTES, MAX_DATA_REQUESTS, MAX_DATA_RESULT_BYTES, MAX_EVENT_BYTES,
    MAX_MEMORY_LIMIT_BYTES, MAX_MESSAGE_BYTES, MAX_PLUGIN_BINDINGS, MAX_SCRIPT_BYTES,
    MIN_MEMORY_LIMIT_BYTES, PluginBindingValue, PluginCommand, PluginLog, PluginUpdate,
    decode_canvas_buffers, validate_binding_entry, validate_commands, validate_logs,
};
use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;
use std::{
    collections::BTreeMap,
    fmt,
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use wasmtime::{
    Caller, Config, Engine, Instance, InstancePre, Linker, Memory, Module, ResourceLimiter, Store,
    StoreLimits, StoreLimitsBuilder, Trap, TypedFunc, bail, format_err,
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
const HOST_RESULT_BYTES: usize = 40;
const MAX_DATA_WIRE_REQ_BYTES: usize = 2048;

#[derive(Clone)]
pub struct SandboxConfig {
    /// Linear memory limit in bytes (4 MiB..=16 MiB, default 8 MiB).
    pub memory_limit_bytes: usize,
    /// Fuel budget per event dispatch.
    pub fuel_limit: u64,
    /// Fuel budget for runtime initialization & top-level script evaluation.
    pub init_fuel_limit: u64,
    /// Watchdog 2 ms epoch ticks allowed per event dispatch.
    pub epoch_deadline_ticks: u64,
    /// Watchdog 2 ms epoch ticks allowed for initialization.
    pub init_epoch_deadline_ticks: u64,
    /// Optional read-only data provider queried synchronously by `useData(id, query?)`.
    pub data: Option<Arc<dyn DataAccess>>,
    /// Optional statically declared command allowlist enforced at runtime.
    pub allowed_commands: Option<Vec<String>>,
}

impl fmt::Debug for SandboxConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SandboxConfig")
            .field("memory_limit_bytes", &self.memory_limit_bytes)
            .field("fuel_limit", &self.fuel_limit)
            .field("init_fuel_limit", &self.init_fuel_limit)
            .field("epoch_deadline_ticks", &self.epoch_deadline_ticks)
            .field("init_epoch_deadline_ticks", &self.init_epoch_deadline_ticks)
            .field("has_data", &self.data.is_some())
            .field("allowed_commands", &self.allowed_commands)
            .finish()
    }
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            memory_limit_bytes: DEFAULT_MEMORY_LIMIT_BYTES,
            fuel_limit: DEFAULT_FUEL,
            init_fuel_limit: DEFAULT_INIT_FUEL,
            epoch_deadline_ticks: DEFAULT_EPOCH_DEADLINE_TICKS,
            init_epoch_deadline_ticks: DEFAULT_INIT_EPOCH_DEADLINE_TICKS,
            data: None,
            allowed_commands: None,
        }
    }
}

/// Typed runtime/sandbox error returned by [`JsSandbox`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    WasmTrap(Trap),
    HostMemoryLimit,
    JsOom(String),
    JsException(String),
    ProtocolViolation(String),
}

impl SandboxError {
    /// Map this typed error to its [`FailureKind`] without string inspection.
    pub const fn failure_kind(&self) -> FailureKind {
        match self {
            Self::WasmTrap(Trap::OutOfFuel) => FailureKind::FuelExhausted,
            Self::WasmTrap(Trap::Interrupt) => FailureKind::EpochTimeout,
            Self::WasmTrap(_) => FailureKind::RuntimeTrap,
            Self::HostMemoryLimit | Self::JsOom(_) => FailureKind::OutOfMemory,
            Self::JsException(_) | Self::ProtocolViolation(_) => FailureKind::ScriptError,
        }
    }
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WasmTrap(trap) => write!(f, "Wasm trap: {trap}"),
            Self::HostMemoryLimit => f.write_str("plugin host memory limit exceeded"),
            Self::JsOom(msg) => write!(f, "JS out of memory: {msg}"),
            Self::JsException(msg) => write!(f, "JS error: {msg}"),
            Self::ProtocolViolation(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for SandboxError {}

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

    /// Whether the Wasm store's linear memory / C stack may be mid-operation and must be dropped.
    pub fn corrupts_vm(self) -> bool {
        matches!(
            self,
            Self::FuelExhausted | Self::EpochTimeout | Self::RuntimeTrap
        )
    }
}

/// What one dispatch produced: incremental state diff, packed canvas draws,
/// commands, and log lines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dispatch {
    pub update: PluginUpdate,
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
    logs: Vec<PluginLog>,
    #[serde(default)]
    dropped_logs: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostDataQueryReq<'a> {
    id: &'a str,
    #[serde(borrow)]
    query: Option<&'a RawValue>,
}

struct ValidatedStateDiff(BTreeMap<String, Option<PluginBindingValue>>);

impl<'de> Deserialize<'de> for ValidatedStateDiff {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct DiffVisitor;

        impl<'de> serde::de::Visitor<'de> for DiffVisitor {
            type Value = ValidatedStateDiff;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a plugin state diff map")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut state_diff = BTreeMap::new();
                let mut bindings_bytes = 0usize;
                while let Some((k, v)) = map.next_entry::<String, Option<PluginBindingValue>>()? {
                    if state_diff.len() >= MAX_PLUGIN_BINDINGS {
                        return Err(serde::de::Error::custom(
                            "too many plugin state diff entries",
                        ));
                    }
                    validate_binding_entry(&k, v.as_ref(), &mut bindings_bytes)
                        .map_err(serde::de::Error::custom)?;
                    state_diff.insert(k, v);
                }
                Ok(ValidatedStateDiff(state_diff))
            }
        }

        deserializer.deserialize_map(DiffVisitor)
    }
}

struct SandboxLimiter {
    inner: StoreLimits,
    hit_limit: bool,
}

impl SandboxLimiter {
    fn new(memory_limit_bytes: usize) -> Self {
        Self {
            inner: StoreLimitsBuilder::new()
                .memory_size(memory_limit_bytes)
                .instances(1)
                .tables(1)
                .memories(1)
                .build(),
            hit_limit: false,
        }
    }
}

impl ResourceLimiter for SandboxLimiter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let allowed = self.inner.memory_growing(current, desired, maximum)?;
        if !allowed {
            self.hit_limit = true;
        }
        Ok(allowed)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.inner.table_growing(current, desired, maximum)
    }

    fn instances(&self) -> usize {
        self.inner.instances()
    }

    fn tables(&self) -> usize {
        self.inner.tables()
    }

    fn memories(&self) -> usize {
        self.inner.memories()
    }
}

struct SandboxStore {
    limits: SandboxLimiter,
    data: Option<Arc<dyn DataAccess>>,
    data_calls_remaining: usize,
    data_bytes_remaining: usize,
}

impl SandboxStore {
    fn new(limits: SandboxLimiter, data: Option<Arc<dyn DataAccess>>) -> Self {
        Self {
            limits,
            data,
            data_calls_remaining: MAX_DATA_REQUESTS,
            data_bytes_remaining: MAX_DATA_EVENT_BYTES,
        }
    }

    fn reset_data_budget(&mut self) {
        self.data_calls_remaining = MAX_DATA_REQUESTS;
        self.data_bytes_remaining = MAX_DATA_EVENT_BYTES;
    }
}

struct Api {
    instance: Instance,
    qjs_eval: TypedFunc<(u32, u32, u32, i32), i32>,
    qjs_set_clock: TypedFunc<(f64, f64), ()>,
    qjs_clear_outputs: TypedFunc<(), ()>,
    qjs_set_memory_limit: Option<TypedFunc<u32, ()>>,
    qjs_alloc: Option<TypedFunc<u32, u32>>,
    qjs_free: Option<TypedFunc<u32, ()>>,
    qjs_dispatch: Option<TypedFunc<(u32, u32), i32>>,
    qjs_run_gc: Option<TypedFunc<(), ()>>,
    qjs_mem_used: Option<TypedFunc<(), u32>>,
}

fn lazy_func<P: wasmtime::WasmParams, R: wasmtime::WasmResults>(
    slot: &mut Option<TypedFunc<P, R>>,
    instance: &Instance,
    store: &mut Store<SandboxStore>,
    name: &str,
) -> wasmtime::Result<TypedFunc<P, R>> {
    if let Some(f) = slot.as_ref() {
        return Ok(f.clone());
    }
    let f = instance.get_typed_func(store, name)?;
    *slot = Some(f.clone());
    Ok(f)
}

impl Api {
    fn new(instance: &Instance, store: &mut Store<SandboxStore>) -> wasmtime::Result<Self> {
        Ok(Self {
            instance: *instance,
            qjs_eval: instance.get_typed_func(&mut *store, "qjs_eval")?,
            qjs_set_clock: instance.get_typed_func(&mut *store, "qjs_set_clock")?,
            qjs_clear_outputs: instance.get_typed_func(&mut *store, "qjs_clear_outputs")?,
            qjs_set_memory_limit: None,
            qjs_alloc: None,
            qjs_free: None,
            qjs_dispatch: None,
            qjs_run_gc: None,
            qjs_mem_used: None,
        })
    }

    fn set_memory_limit(
        &mut self,
        store: &mut Store<SandboxStore>,
    ) -> wasmtime::Result<TypedFunc<u32, ()>> {
        lazy_func(
            &mut self.qjs_set_memory_limit,
            &self.instance,
            store,
            "qjs_set_memory_limit",
        )
    }

    fn alloc(&mut self, store: &mut Store<SandboxStore>) -> wasmtime::Result<TypedFunc<u32, u32>> {
        lazy_func(&mut self.qjs_alloc, &self.instance, store, "qjs_alloc")
    }

    fn free(&mut self, store: &mut Store<SandboxStore>) -> wasmtime::Result<TypedFunc<u32, ()>> {
        lazy_func(&mut self.qjs_free, &self.instance, store, "qjs_free")
    }

    fn dispatch(
        &mut self,
        store: &mut Store<SandboxStore>,
    ) -> wasmtime::Result<TypedFunc<(u32, u32), i32>> {
        lazy_func(
            &mut self.qjs_dispatch,
            &self.instance,
            store,
            "qjs_dispatch",
        )
    }

    fn run_gc(&mut self, store: &mut Store<SandboxStore>) -> wasmtime::Result<TypedFunc<(), ()>> {
        lazy_func(&mut self.qjs_run_gc, &self.instance, store, "qjs_run_gc")
    }

    fn mem_used(
        &mut self,
        store: &mut Store<SandboxStore>,
    ) -> wasmtime::Result<TypedFunc<(), u32>> {
        lazy_func(
            &mut self.qjs_mem_used,
            &self.instance,
            store,
            "qjs_mem_used",
        )
    }
}

const EPOCH_TICK_INTERVAL: Duration = Duration::from_millis(2);
static LIVE_SCHEDULERS: AtomicUsize = AtomicUsize::new(0);

struct EpochGateState {
    active_calls: usize,
    shutdown: bool,
    watchdog_running: bool,
}

pub(crate) struct EpochGate {
    engine: Engine,
    state: Mutex<EpochGateState>,
    wake: Condvar,
}

impl EpochGate {
    fn new(engine: Engine) -> Self {
        Self {
            engine,
            state: Mutex::new(EpochGateState {
                active_calls: 0,
                shutdown: false,
                watchdog_running: false,
            }),
            wake: Condvar::new(),
        }
    }

    fn request_idle_shutdown(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.shutdown = true;
        if state.active_calls == 0 && LIVE_SCHEDULERS.load(Ordering::Acquire) == 0 {
            self.wake.notify_all();
        }
    }
}

pub(crate) fn notify_scheduler_started() {
    LIVE_SCHEDULERS.fetch_add(1, Ordering::AcqRel);
    if let Some(gate) = shared_epoch_gate() {
        let mut state = gate.state.lock().unwrap_or_else(|e| e.into_inner());
        state.shutdown = false;
    }
}

pub(crate) fn notify_scheduler_stopped() {
    let prev = LIVE_SCHEDULERS.fetch_sub(1, Ordering::AcqRel);
    if prev == 1
        && let Some(gate) = shared_epoch_gate()
    {
        gate.request_idle_shutdown();
    }
}

fn spawn_epoch_watchdog(gate: &Arc<EpochGate>) -> std::io::Result<()> {
    let gate = gate.clone();
    std::thread::Builder::new()
        .name("plugin-epoch-watchdog".into())
        .spawn(move || {
            let mut next_tick: Option<Instant> = None;
            let mut state = gate.state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if state.active_calls == 0 {
                    next_tick = None;
                    if state.shutdown && LIVE_SCHEDULERS.load(Ordering::Acquire) == 0 {
                        state.watchdog_running = false;
                        break;
                    }
                    state = gate.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                let now = Instant::now();
                let deadline = *next_tick.get_or_insert(now + EPOCH_TICK_INTERVAL);
                if now >= deadline {
                    next_tick = Some(now + EPOCH_TICK_INTERVAL);
                    drop(state);
                    gate.engine.increment_epoch();
                    state = gate.state.lock().unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                let wait_for = deadline.saturating_duration_since(now);
                let (next_state, _) = gate
                    .wake
                    .wait_timeout(state, wait_for)
                    .unwrap_or_else(|e| e.into_inner());
                state = next_state;
            }
        })
        .map(|_| ())
}

struct EpochGuard(Arc<EpochGate>);

impl EpochGuard {
    fn enter(gate: Arc<EpochGate>) -> Self {
        {
            let mut state = gate.state.lock().unwrap_or_else(|e| e.into_inner());
            state.active_calls += 1;
            state.shutdown = false;
            if !state.watchdog_running {
                if spawn_epoch_watchdog(&gate).is_ok() {
                    state.watchdog_running = true;
                }
            } else if state.active_calls == 1 {
                gate.wake.notify_one();
            }
        }
        Self(gate)
    }
}

impl Drop for EpochGuard {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active_calls = state.active_calls.saturating_sub(1);
        if state.active_calls == 0 && state.shutdown && LIVE_SCHEDULERS.load(Ordering::Acquire) == 0
        {
            self.0.wake.notify_all();
        }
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
    instance_pre: InstancePre<SandboxStore>,
    epoch_gate: Arc<EpochGate>,
    snapshot: PreInitSnapshot,
}

fn build_pre_init_snapshot(
    engine: &Engine,
    instance_pre: &InstancePre<SandboxStore>,
) -> wasmtime::Result<PreInitSnapshot> {
    let limits = SandboxLimiter::new(DEFAULT_MEMORY_LIMIT_BYTES);
    let mut store = Store::new(engine, SandboxStore::new(limits, None));
    store.limiter(|s| &mut s.limits);
    store.set_fuel(DEFAULT_INIT_FUEL)?;
    store.set_epoch_deadline(DEFAULT_INIT_EPOCH_DEADLINE_TICKS);

    let instance = instance_pre.instantiate(&mut store)?;
    if let Some(init_fn) = instance.get_func(&mut store, "_initialize") {
        init_fn.typed::<(), ()>(&store)?.call(&mut store, ())?;
    }
    let memory = instance
        .get_memory(&mut store, "memory")
        .ok_or_else(|| format_err!("missing interpreter memory"))?;
    let qjs_init: TypedFunc<(u32, u32), u32> = instance.get_typed_func(&mut store, "qjs_init")?;
    let mut api = Api::new(&instance, &mut store)?;
    let js_heap_limit = DEFAULT_MEMORY_LIMIT_BYTES
        .saturating_sub(1536 * 1024)
        .max(512 * 1024) as u32;
    let res_ptr = qjs_init.call(&mut store, (js_heap_limit, STACK_LIMIT_BYTES))?;
    if res_ptr == 0 {
        bail!("QuickJS-NG template initialization failed");
    }
    let name_bytes = b"<plugin>\0";
    let name_ptr = api
        .alloc(&mut store)?
        .call(&mut store, name_bytes.len() as u32)?;
    let scratch_ptr = api
        .alloc(&mut store)?
        .call(&mut store, INITIAL_SCRATCH as u32)?;
    if name_ptr == 0 || scratch_ptr == 0 {
        bail!("QuickJS-NG template scratch allocation failed");
    }
    memory.write(&mut store, name_ptr as usize, name_bytes)?;

    let prelude_bytes = PRELUDE.as_bytes();
    let prelude_ptr = api
        .alloc(&mut store)?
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
    api.free(&mut store)?.call(&mut store, prelude_ptr)?;
    if rc != 0 {
        bail!("QuickJS-NG prelude initialization failed");
    }
    api.qjs_clear_outputs.call(&mut store, ())?;
    api.run_gc(&mut store)?.call(&mut store, ())?;

    Ok(PreInitSnapshot {
        memory: memory.data(&store).to_vec(),
        res_ptr: res_ptr as usize,
        name_ptr,
        scratch_ptr,
    })
}

static SHARED_RUNTIME: OnceLock<std::result::Result<SharedRuntime, String>> = OnceLock::new();

fn shared_epoch_gate() -> Option<Arc<EpochGate>> {
    SHARED_RUNTIME
        .get()
        .and_then(|r| r.as_ref().ok())
        .map(|r| r.epoch_gate.clone())
}

fn shared_runtime() -> Result<&'static SharedRuntime, SandboxError> {
    SHARED_RUNTIME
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
                let imports: Vec<_> = module.imports().collect();
                if imports.len() != 1
                    || imports[0].module() != "nanatype"
                    || imports[0].name() != "host_data_query"
                {
                    bail!("pinned QuickJS-NG module must import only nanatype::host_data_query");
                }

                let mut linker = Linker::<SandboxStore>::new(&engine);
                linker.func_wrap(
                    "nanatype",
                    "host_data_query",
                    |mut caller: Caller<'_, SandboxStore>,
                     req_ptr: u32,
                     req_len: u32,
                     out_ptr: u32,
                     out_cap: u32|
                     -> wasmtime::Result<i32> {
                        let memory = caller
                            .get_export("memory")
                            .and_then(|e| e.into_memory())
                            .ok_or_else(|| format_err!("missing interpreter memory"))?;

                        let write_err = |caller: &mut Caller<'_, SandboxStore>,
                                         msg: &str|
                         -> wasmtime::Result<i32> {
                            let bytes = msg.as_bytes();
                            let n = bytes.len().min(out_cap as usize).min(i32::MAX as usize);
                            memory.write(caller, out_ptr as usize, &bytes[..n])?;
                            Ok(-(n as i32))
                        };

                        if req_len as usize > MAX_DATA_WIRE_REQ_BYTES {
                            return write_err(&mut caller, "data query exceeds budget");
                        }
                        let (req_id, query_bytes) = {
                            let mem = memory.data(&caller);
                            let start = req_ptr as usize;
                            let Some(end) = start.checked_add(req_len as usize) else {
                                return write_err(&mut caller, "invalid data query");
                            };
                            let Some(req_slice) = mem.get(start..end) else {
                                return write_err(&mut caller, "invalid data query");
                            };
                            let req: HostDataQueryReq<'_> = match serde_json::from_slice(req_slice)
                            {
                                Ok(r) => r,
                                Err(_) => return write_err(&mut caller, "invalid data query"),
                            };
                            let raw = req.query.map_or(r#"{"kind":"whole"}"#, |r| r.get());
                            if req.id.is_empty()
                                || req.id.len() > 128
                                || !raw.trim_start().starts_with('{')
                            {
                                return write_err(
                                    &mut caller,
                                    "data queries need a short ID and a query object",
                                );
                            }
                            if raw.len() > MAX_DATA_QUERY_BYTES {
                                return write_err(&mut caller, "data query exceeds budget");
                            }
                            (req.id.to_owned(), raw.as_bytes().to_vec())
                        };

                        if caller.data().data_calls_remaining == 0 {
                            return write_err(&mut caller, "at most 8 data queries per dispatch");
                        }
                        let Some(provider) = caller.data().data.clone() else {
                            return write_err(&mut caller, "no data access configured");
                        };
                        caller.data_mut().data_calls_remaining -= 1;

                        let json_bytes = match provider.answer_query(&req_id, &query_bytes) {
                            Ok(bytes) => bytes,
                            Err(msg) => return write_err(&mut caller, &msg),
                        };
                        if json_bytes.len() > MAX_DATA_RESULT_BYTES {
                            return write_err(&mut caller, "data result exceeds budget");
                        }
                        if json_bytes.len() > caller.data().data_bytes_remaining {
                            return write_err(
                                &mut caller,
                                "data results exceed the per-event budget",
                            );
                        }
                        if json_bytes.len() > out_cap as usize {
                            return write_err(&mut caller, "data result exceeds output buffer");
                        }
                        caller.data_mut().data_bytes_remaining -= json_bytes.len();
                        memory.write(&mut caller, out_ptr as usize, &json_bytes)?;
                        Ok(json_bytes.len() as i32)
                    },
                )?;

                let instance_pre = linker.instantiate_pre(&module)?;
                let snapshot = build_pre_init_snapshot(&engine, &instance_pre)?;
                let epoch_gate = Arc::new(EpochGate::new(engine.clone()));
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
        .map_err(|e| SandboxError::ProtocolViolation(e.clone()))
}

#[allow(unsafe_code)]
fn fixed_module(engine: &Engine) -> wasmtime::Result<Module> {
    // SAFETY: bytes are embedded directly from this crate's build.rs, which
    // verifies the pinned Wasm SHA-256 and compiles it for TARGET using the
    // locked Wasmtime version and matching Config settings. No filesystem
    // cache, package data, or plugin input reaches this API.
    unsafe { Module::deserialize(engine, COMPILED_VM) }
}

pub(crate) fn host_wall_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

pub(crate) fn host_mono_ms() -> f64 {
    static MONO_START: OnceLock<Instant> = OnceLock::new();
    MONO_START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Isolated QuickJS-NG sandbox backed by a single Wasmtime `Store`.
pub struct JsSandbox {
    store: Store<SandboxStore>,
    memory: Memory,
    api: Api,
    config: SandboxConfig,
    res_ptr: usize,
    name_ptr: u32,
    scratch_ptr: u32,
    scratch_cap: usize,
    epoch_gate: Arc<EpochGate>,
    subscribed_events: EventMask,
    initial_dispatch: Option<Dispatch>,
}

impl JsSandbox {
    /// Instantiate a QuickJS-NG sandbox with default 8 MiB memory cap and evaluate `source`.
    pub fn new(source: &str) -> Result<Self, SandboxError> {
        Self::with_config(source, SandboxConfig::default())
    }

    /// Instantiate a QuickJS-NG sandbox with explicit [`SandboxConfig`].
    pub fn with_config(source: &str, config: SandboxConfig) -> Result<Self, SandboxError> {
        Self::with_clocks(source, config, host_wall_ms(), host_mono_ms())
    }

    /// Instantiate a QuickJS-NG sandbox with explicit [`SandboxConfig`] and initial host clocks.
    pub fn with_clocks(
        source: &str,
        mut config: SandboxConfig,
        wall_ms: f64,
        mono_ms: f64,
    ) -> Result<Self, SandboxError> {
        if source.len() > MAX_SCRIPT_BYTES {
            return Err(SandboxError::ProtocolViolation(format!(
                "plugin source exceeds {MAX_SCRIPT_BYTES} byte budget"
            )));
        }
        if config.memory_limit_bytes > MAX_MEMORY_LIMIT_BYTES {
            return Err(SandboxError::ProtocolViolation(format!(
                "plugin memory limit {} exceeds maximum {} bytes",
                config.memory_limit_bytes, MAX_MEMORY_LIMIT_BYTES
            )));
        }
        config.memory_limit_bytes = config
            .memory_limit_bytes
            .clamp(MIN_MEMORY_LIMIT_BYTES, MAX_MEMORY_LIMIT_BYTES);

        let runtime = shared_runtime()?;
        let _epoch = EpochGuard::enter(runtime.epoch_gate.clone());
        let limits = SandboxLimiter::new(config.memory_limit_bytes);
        let mut store = Store::new(
            &runtime.engine,
            SandboxStore::new(limits, config.data.clone()),
        );
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(config.init_fuel_limit)
            .map_err(|e| map_store_err(&store, e))?;
        store.set_epoch_deadline(config.init_epoch_deadline_ticks);

        let instance = runtime
            .instance_pre
            .instantiate(&mut store)
            .map_err(|e| map_store_err(&store, e))?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| SandboxError::ProtocolViolation("missing interpreter memory".into()))?;
        let mut api = Api::new(&instance, &mut store).map_err(|e| map_store_err(&store, e))?;

        // Restore clean pre-initialized QuickJS-NG + prelude snapshot (< 1 ms).
        let snap = &runtime.snapshot;
        let current_pages = memory.size(&store);
        let target_pages = (snap.memory.len() / 65536) as u64;
        if target_pages > current_pages {
            memory
                .grow(&mut store, target_pages - current_pages)
                .map_err(|e| map_store_err(&store, e))?;
        }
        memory.data_mut(&mut store)[..snap.memory.len()].copy_from_slice(&snap.memory);
        if config.memory_limit_bytes != DEFAULT_MEMORY_LIMIT_BYTES {
            let js_heap_limit = config
                .memory_limit_bytes
                .saturating_sub(1536 * 1024)
                .max(512 * 1024) as u32;
            api.set_memory_limit(&mut store)
                .map_err(|e| map_store_err(&store, e))?
                .call(&mut store, js_heap_limit)
                .map_err(|e| map_store_err(&store, e))?;
        }

        let mut vm = Self {
            store,
            memory,
            api,
            config,
            res_ptr: snap.res_ptr,
            name_ptr: snap.name_ptr,
            scratch_ptr: snap.scratch_ptr,
            scratch_cap: INITIAL_SCRATCH,
            epoch_gate: runtime.epoch_gate.clone(),
            subscribed_events: EventMask::NONE,
            initial_dispatch: None,
        };

        vm.store.data_mut().reset_data_budget();
        vm.set_clock(wall_ms, mono_ms)?;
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
    pub fn js_heap_bytes(&mut self) -> Result<usize, SandboxError> {
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store
            .set_fuel(self.config.fuel_limit)
            .map_err(|e| self.map_err(e))?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        let f = self
            .api
            .mem_used(&mut self.store)
            .map_err(|e| self.map_err(e))?;
        Ok(f.call(&mut self.store, ()).map_err(|e| self.map_err(e))? as usize)
    }

    /// Trigger QuickJS-NG cycle-collecting GC (`JS_RunGC`) during idle periods.
    pub fn run_gc(&mut self) -> Result<(), SandboxError> {
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store
            .set_fuel(self.config.fuel_limit)
            .map_err(|e| self.map_err(e))?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        let f = self
            .api
            .run_gc(&mut self.store)
            .map_err(|e| self.map_err(e))?;
        f.call(&mut self.store, ()).map_err(|e| self.map_err(e))?;
        Ok(())
    }

    /// Dispatch a [`HostEvent`] and return only the [`PluginUpdate`].
    pub fn event(&mut self, event: &HostEvent) -> Result<PluginUpdate, SandboxError> {
        self.dispatch(event).map(|d| d.update)
    }

    /// Dispatch a [`HostEvent`].
    pub fn dispatch(&mut self, event: &HostEvent) -> Result<Dispatch, SandboxError> {
        let mono_ms = match event {
            HostEvent::Tick { now_ms } => *now_ms,
            _ => host_mono_ms(),
        };
        self.dispatch_with_clocks(event, host_wall_ms(), mono_ms)
    }

    /// Dispatch a [`HostEvent`] with explicit wall and monotonic clock values (in ms).
    pub fn dispatch_with_clocks(
        &mut self,
        event: &HostEvent,
        wall_ms: f64,
        mono_ms: f64,
    ) -> Result<Dispatch, SandboxError> {
        if let HostEvent::Command { id, .. } = event
            && !self.is_command_allowed(id)
        {
            return Err(SandboxError::ProtocolViolation(format!(
                "command `{id}` is not declared by this plugin"
            )));
        }
        let bytes = serde_json::to_vec(event)
            .map_err(|e| SandboxError::ProtocolViolation(e.to_string()))?;
        self.dispatch_serialized_with_clocks(&bytes, wall_ms, mono_ms)
    }

    /// Dispatch pre-serialized JSON event bytes without re-encoding on the scheduler thread.
    pub fn dispatch_serialized(
        &mut self,
        json_bytes: &[u8],
        mono_ms: f64,
    ) -> Result<Dispatch, SandboxError> {
        self.dispatch_serialized_with_clocks(json_bytes, host_wall_ms(), mono_ms)
    }

    fn dispatch_serialized_with_clocks(
        &mut self,
        json_bytes: &[u8],
        wall_ms: f64,
        mono_ms: f64,
    ) -> Result<Dispatch, SandboxError> {
        if json_bytes.len() > MAX_EVENT_BYTES {
            return Err(SandboxError::ProtocolViolation(
                "event exceeds size budget".into(),
            ));
        }
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store
            .set_fuel(self.config.fuel_limit)
            .map_err(|e| self.map_err(e))?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        self.store.data_mut().reset_data_budget();
        self.set_clock(wall_ms, mono_ms)?;
        self.dispatch_raw(json_bytes)?;
        self.read_host_result()
    }

    fn is_command_allowed(&self, id: &str) -> bool {
        self.config
            .allowed_commands
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|cmd| cmd == id))
    }

    fn map_err(&self, err: wasmtime::Error) -> SandboxError {
        map_store_err(&self.store, err)
    }

    fn set_clock(&mut self, wall_ms: f64, mono_ms: f64) -> Result<(), SandboxError> {
        self.api
            .qjs_set_clock
            .call(&mut self.store, (wall_ms, mono_ms))
            .map_err(|e| self.map_err(e))
    }

    fn write_scratch_nul(&mut self, bytes: &[u8]) -> Result<(u32, u32), SandboxError> {
        let needed = bytes.len() + 1;
        if needed > MAX_MESSAGE_BYTES + 1 {
            return Err(SandboxError::ProtocolViolation(format!(
                "input payload exceeds {MAX_MESSAGE_BYTES} byte budget"
            )));
        }
        if needed > self.scratch_cap {
            let new_cap = needed.next_power_of_two().min(MAX_MESSAGE_BYTES + 1);
            let alloc = self
                .api
                .alloc(&mut self.store)
                .map_err(|e| self.map_err(e))?;
            let new_ptr = alloc
                .call(&mut self.store, new_cap as u32)
                .map_err(|e| self.map_err(e))?;
            if new_ptr == 0 {
                return Err(if self.store.data().limits.hit_limit {
                    SandboxError::HostMemoryLimit
                } else {
                    SandboxError::JsOom("QuickJS-NG scratch allocation failed".into())
                });
            }
            let free = self
                .api
                .free(&mut self.store)
                .map_err(|e| self.map_err(e))?;
            free.call(&mut self.store, self.scratch_ptr)
                .map_err(|e| self.map_err(e))?;
            self.scratch_ptr = new_ptr;
            self.scratch_cap = new_cap;
        }
        let dst = self.memory.data_mut(&mut self.store);
        let start = self.scratch_ptr as usize;
        dst[start..start + bytes.len()].copy_from_slice(bytes);
        dst[start + bytes.len()] = 0;
        Ok((self.scratch_ptr, bytes.len() as u32))
    }

    fn check_c_rc(&mut self, rc: i32) -> Result<(), SandboxError> {
        if rc == 0 {
            return Ok(());
        }
        let err = self.read_last_error()?;
        let _ = self.api.qjs_clear_outputs.call(&mut self.store, ());
        if self.store.data().limits.hit_limit {
            Err(SandboxError::HostMemoryLimit)
        } else if rc == -2 {
            Err(SandboxError::JsOom(err))
        } else {
            Err(SandboxError::JsException(err))
        }
    }

    fn eval_cstr(&mut self, code: &[u8], flags: i32) -> Result<(), SandboxError> {
        let (ptr, len) = self.write_scratch_nul(code)?;
        let rc = self
            .api
            .qjs_eval
            .call(&mut self.store, (ptr, len, self.name_ptr, flags))
            .map_err(|e| self.map_err(e))?;
        self.check_c_rc(rc)
    }

    fn dispatch_raw(&mut self, json_bytes: &[u8]) -> Result<(), SandboxError> {
        let (ptr, len) = self.write_scratch_nul(json_bytes)?;
        let dispatch = self
            .api
            .dispatch(&mut self.store)
            .map_err(|e| self.map_err(e))?;
        let rc = dispatch
            .call(&mut self.store, (ptr, len))
            .map_err(|e| self.map_err(e))?;
        self.check_c_rc(rc)
    }

    fn read_header(&self) -> Result<[u32; 10], SandboxError> {
        let mem = self.memory.data(&self.store);
        let end = self.res_ptr.checked_add(HOST_RESULT_BYTES).ok_or_else(|| {
            SandboxError::ProtocolViolation("host result header out of bounds".into())
        })?;
        let raw = mem.get(self.res_ptr..end).ok_or_else(|| {
            SandboxError::ProtocolViolation("host result header out of bounds".into())
        })?;
        let mut words = [0u32; 10];
        for (i, &chunk) in raw.as_chunks::<4>().0.iter().enumerate() {
            words[i] = u32::from_le_bytes(chunk);
        }
        Ok(words)
    }

    fn read_last_error(&self) -> Result<String, SandboxError> {
        let [_, _, _, _, _, _, err_ptr, err_len, _, _] = self.read_header()?;
        if err_ptr == 0 || err_len == 0 {
            return Ok("unknown QuickJS-NG error".into());
        }
        let len = (err_len as usize).min(4096);
        let mem = self.memory.data(&self.store);
        let start = err_ptr as usize;
        let end = start
            .checked_add(len)
            .ok_or_else(|| SandboxError::ProtocolViolation("error string out of bounds".into()))?;
        let slice = mem
            .get(start..end)
            .ok_or_else(|| SandboxError::ProtocolViolation("error string out of bounds".into()))?;
        Ok(String::from_utf8_lossy(slice).into_owned())
    }

    fn read_host_result(&mut self) -> Result<Dispatch, SandboxError> {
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

        fn mem_slice<'a>(
            mem: &'a [u8],
            ptr: u32,
            len: u32,
            over_budget_msg: &str,
        ) -> Result<Option<&'a [u8]>, SandboxError> {
            if len == 0 {
                return Ok(None);
            }
            let len = len as usize;
            if len > MAX_MESSAGE_BYTES {
                return Err(SandboxError::ProtocolViolation(over_budget_msg.to_owned()));
            }
            let start = ptr as usize;
            let end = start.checked_add(len).ok_or_else(|| {
                SandboxError::ProtocolViolation("plugin output slice out of bounds".into())
            })?;
            let slice = mem.get(start..end).ok_or_else(|| {
                SandboxError::ProtocolViolation("plugin output slice out of bounds".into())
            })?;
            Ok(Some(slice))
        }

        type DispatchOutputs = (
            BTreeMap<String, Option<PluginBindingValue>>,
            Vec<crate::CanvasBuffer>,
            MetaEnvelope,
        );
        // Borrow linear memory slices directly for single-pass decoding, then release C buffers.
        let decoded = (|| -> Result<DispatchOutputs, SandboxError> {
            let mem = self.memory.data(&self.store);
            let diff_slice = mem_slice(
                mem,
                diff_ptr,
                diff_len,
                &format!("plugin state diff exceeds {MAX_MESSAGE_BYTES} byte budget"),
            )?;
            let canvas_slice = mem_slice(
                mem,
                canvas_ptr,
                canvas_len,
                &format!("plugin canvas buffer exceeds {MAX_MESSAGE_BYTES} byte budget"),
            )?;
            let meta_slice = mem_slice(
                mem,
                meta_ptr,
                meta_len,
                &format!("plugin meta exceeds {MAX_MESSAGE_BYTES} byte budget"),
            )?;

            // 1. State diff decoded and validated directly from borrowed slice (no Value AST).
            let state_diff = match diff_slice {
                Some(slice) => {
                    serde_json::from_slice::<ValidatedStateDiff>(slice)
                        .map_err(|e| SandboxError::ProtocolViolation(e.to_string()))?
                        .0
                }
                None => BTreeMap::new(),
            };

            // 2. Packed binary DrawCommand canvas buffers decoded & validated in one pass.
            let canvases = match canvas_slice {
                Some(slice) => {
                    decode_canvas_buffers(slice).map_err(SandboxError::ProtocolViolation)?
                }
                None => Vec::new(),
            };

            // 3. Meta (commands, logs) decoded and validated in one pass.
            let meta = match meta_slice {
                Some(slice) => serde_json::from_slice::<MetaEnvelope>(slice)
                    .map_err(|e| SandboxError::ProtocolViolation(e.to_string()))?,
                None => MetaEnvelope::default(),
            };
            Ok((state_diff, canvases, meta))
        })();

        if diff_len != 0 || canvas_len != 0 || meta_len != 0 {
            if decoded.is_err() {
                let _ = self.api.qjs_clear_outputs.call(&mut self.store, ());
            } else {
                self.api
                    .qjs_clear_outputs
                    .call(&mut self.store, ())
                    .map_err(|e| self.map_err(e))?;
            }
        }

        let (state_diff, canvases, meta) = decoded?;

        if let Some(commands) = &meta.commands {
            validate_commands(commands).map_err(SandboxError::ProtocolViolation)?;
            if let Some(cmd) = commands.iter().find(|c| !self.is_command_allowed(&c.id)) {
                return Err(SandboxError::ProtocolViolation(format!(
                    "undeclared command `{}`",
                    cmd.id
                )));
            }
        }
        validate_logs(&meta.logs).map_err(SandboxError::ProtocolViolation)?;

        let update = PluginUpdate {
            state_diff,
            canvases,
            commands: meta.commands,
            subscribed_events,
        };

        Ok(Dispatch {
            update,
            logs: meta.logs,
            dropped_logs: meta.dropped_logs,
        })
    }
}

fn map_store_err(store: &Store<SandboxStore>, err: wasmtime::Error) -> SandboxError {
    if store.data().limits.hit_limit {
        return SandboxError::HostMemoryLimit;
    }
    if let Some(&trap) = err.downcast_ref::<Trap>() {
        return SandboxError::WasmTrap(trap);
    }
    SandboxError::ProtocolViolation(format!("{err:#}"))
}
