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
use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use wasmtime::{
    Caller, Config, Engine, Instance, InstancePre, Linker, Memory, Module, Store, StoreLimits,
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
const HOST_RESULT_BYTES: usize = 40;
const MAX_DATA_WIRE_REQ_BYTES: usize = 2048;

#[derive(Clone)]
pub struct SandboxConfig {
    /// Linear memory limit in bytes (2 MiB..=16 MiB, default 8 MiB).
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
    /// Host UI locale tag used for resolving localized `defineCommand` labels.
    pub locale: String,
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
            .field("locale", &self.locale)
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
            locale: "en-US".to_owned(),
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

    /// Whether the Wasm store's linear memory / C stack may be mid-operation and must be dropped.
    pub fn corrupts_vm(self) -> bool {
        matches!(
            self,
            Self::FuelExhausted | Self::EpochTimeout | Self::RuntimeTrap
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
    #[serde(default = "default_whole_query")]
    query: serde_json::Value,
}

fn default_whole_query() -> serde_json::Value {
    serde_json::json!({ "kind": "whole" })
}

fn json_fits_budget(val: &serde_json::Value, remaining: &mut usize) -> bool {
    let cost = match val {
        serde_json::Value::Null => 4,
        serde_json::Value::Bool(b) => if *b { 4 } else { 5 },
        serde_json::Value::Number(_) => 8,
        serde_json::Value::String(s) => 2 + s.len(),
        serde_json::Value::Array(arr) => {
            if *remaining < 2 {
                return false;
            }
            *remaining -= 2;
            for (i, item) in arr.iter().enumerate() {
                if i > 0 {
                    if *remaining == 0 {
                        return false;
                    }
                    *remaining -= 1;
                }
                if !json_fits_budget(item, remaining) {
                    return false;
                }
            }
            return true;
        }
        serde_json::Value::Object(map) => {
            if *remaining < 2 {
                return false;
            }
            *remaining -= 2;
            for (i, (k, v)) in map.iter().enumerate() {
                let overhead = 3 + k.len() + usize::from(i > 0);
                if *remaining < overhead {
                    return false;
                }
                *remaining -= overhead;
                if !json_fits_budget(v, remaining) {
                    return false;
                }
            }
            return true;
        }
    };
    if *remaining < cost {
        return false;
    }
    *remaining -= cost;
    true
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
                while let Some((k, v)) =
                    map.next_entry::<String, Option<PluginBindingValue>>()?
                {
                    if state_diff.len() >= MAX_PLUGIN_BINDINGS {
                        return Err(serde::de::Error::custom("too many plugin state diff entries"));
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

struct SandboxStore {
    limits: StoreLimits,
    data: Option<Arc<dyn DataAccess>>,
    data_calls_remaining: usize,
    data_bytes_remaining: usize,
}

impl SandboxStore {
    fn new(limits: StoreLimits, data: Option<Arc<dyn DataAccess>>) -> Self {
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
    qjs_clear_outputs: TypedFunc<(), ()>,
    qjs_set_memory_limit: Option<TypedFunc<u32, ()>>,
    qjs_alloc: Option<TypedFunc<u32, u32>>,
    qjs_free: Option<TypedFunc<u32, ()>>,
    qjs_dispatch: Option<TypedFunc<(u32, u32, f64), i32>>,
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
    ) -> wasmtime::Result<TypedFunc<(u32, u32, f64), i32>> {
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
    instance_pre: InstancePre<SandboxStore>,
    epoch_gate: Arc<EpochGate>,
    snapshot: PreInitSnapshot,
}

fn build_pre_init_snapshot(
    engine: &Engine,
    instance_pre: &InstancePre<SandboxStore>,
) -> wasmtime::Result<PreInitSnapshot> {
    let limits = StoreLimitsBuilder::new()
        .memory_size(DEFAULT_MEMORY_LIMIT_BYTES)
        .instances(1)
        .tables(1)
        .memories(1)
        .build();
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
                        let (req_id, query_val) = {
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
                            if req.id.is_empty() || req.id.len() > 128 || !req.query.is_object() {
                                return write_err(
                                    &mut caller,
                                    "data queries need a short ID and a query object",
                                );
                            }
                            let mut budget = MAX_DATA_QUERY_BYTES;
                            if !json_fits_budget(&req.query, &mut budget) {
                                return write_err(&mut caller, "data query exceeds budget");
                            }
                            (req.id.to_owned(), req.query)
                        };

                        if caller.data().data_calls_remaining == 0 {
                            return write_err(&mut caller, "at most 8 data queries per dispatch");
                        }
                        let Some(provider) = caller.data().data.clone() else {
                            return write_err(&mut caller, "no data access configured");
                        };
                        caller.data_mut().data_calls_remaining -= 1;

                        let json_bytes = match provider.answer_bytes(&req_id, &query_val) {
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

pub(crate) fn host_now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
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
    pub fn new(source: &str) -> wasmtime::Result<Self> {
        Self::with_config(source, SandboxConfig::default())
    }

    /// Instantiate a QuickJS-NG sandbox with explicit [`SandboxConfig`].
    pub fn with_config(source: &str, mut config: SandboxConfig) -> wasmtime::Result<Self> {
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
        config.memory_limit_bytes = config.memory_limit_bytes.max(MIN_MEMORY_LIMIT_BYTES);

        let runtime = shared_runtime()?;
        let _epoch = EpochGuard::enter(runtime.epoch_gate.clone());
        let limits = StoreLimitsBuilder::new()
            .memory_size(config.memory_limit_bytes)
            .instances(1)
            .tables(1)
            .memories(1)
            .build();
        let mut store = Store::new(
            &runtime.engine,
            SandboxStore::new(limits, config.data.clone()),
        );
        store.limiter(|s| &mut s.limits);
        store.set_fuel(config.init_fuel_limit)?;
        store.set_epoch_deadline(config.init_epoch_deadline_ticks);

        let instance = runtime.instance_pre.instantiate(&mut store)?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| format_err!("missing interpreter memory"))?;
        let mut api = Api::new(&instance, &mut store)?;

        // Restore clean pre-initialized QuickJS-NG + prelude snapshot (< 1 ms).
        let snap = &runtime.snapshot;
        let current_pages = memory.size(&store);
        let target_pages = (snap.memory.len() / 65536) as u64;
        if target_pages > current_pages {
            memory.grow(&mut store, target_pages - current_pages)?;
        }
        memory.data_mut(&mut store)[..snap.memory.len()].copy_from_slice(&snap.memory);
        if config.memory_limit_bytes != DEFAULT_MEMORY_LIMIT_BYTES {
            let js_heap_limit = config
                .memory_limit_bytes
                .saturating_sub(1536 * 1024)
                .max(512 * 1024) as u32;
            api.set_memory_limit(&mut store)?
                .call(&mut store, js_heap_limit)?;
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

        if !vm.config.locale.is_empty() && vm.config.locale != "en-US" {
            let loc = serde_json::json!({
                "type": "__set_locale",
                "locale": vm.config.locale,
            });
            let bytes = serde_json::to_vec(&loc)?;
            vm.dispatch_raw(&bytes, 0.0)?;
        }

        vm.store.data_mut().reset_data_budget();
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
        let f = self.api.mem_used(&mut self.store)?;
        Ok(f.call(&mut self.store, ())? as usize)
    }

    /// Trigger QuickJS-NG cycle-collecting GC (`JS_RunGC`) during idle periods.
    pub fn run_gc(&mut self) -> wasmtime::Result<()> {
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store.set_fuel(self.config.fuel_limit)?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        let f = self.api.run_gc(&mut self.store)?;
        f.call(&mut self.store, ())?;
        Ok(())
    }

    /// Dispatch a [`HostEvent`] and return only the [`PluginUpdate`].
    pub fn event(&mut self, event: &HostEvent) -> wasmtime::Result<PluginUpdate> {
        self.dispatch(event).map(|d| d.update)
    }

    /// Dispatch a [`HostEvent`].
    pub fn dispatch(&mut self, event: &HostEvent) -> wasmtime::Result<Dispatch> {
        let bytes = serde_json::to_vec(event)?;
        if bytes.len() > MAX_EVENT_BYTES {
            bail!("event exceeds size budget");
        }
        let now = match event {
            HostEvent::Tick { now_ms } => *now_ms,
            _ => host_now_ms(),
        };
        self.dispatch_serialized(&bytes, now)
    }

    /// Dispatch pre-serialized JSON event bytes without re-encoding on the scheduler thread.
    pub fn dispatch_serialized(
        &mut self,
        json_bytes: &[u8],
        now_ms: f64,
    ) -> wasmtime::Result<Dispatch> {
        if json_bytes.len() > MAX_EVENT_BYTES {
            bail!("event exceeds size budget");
        }
        let _epoch = EpochGuard::enter(self.epoch_gate.clone());
        self.store.set_fuel(self.config.fuel_limit)?;
        self.store
            .set_epoch_deadline(self.config.epoch_deadline_ticks);
        self.store.data_mut().reset_data_budget();
        self.dispatch_raw(json_bytes, now_ms)?;
        self.read_host_result()
    }

    fn write_scratch_nul(&mut self, bytes: &[u8]) -> wasmtime::Result<(u32, u32)> {
        let needed = bytes.len() + 1;
        if needed > MAX_MESSAGE_BYTES + 1 {
            bail!("input payload exceeds {} byte budget", MAX_MESSAGE_BYTES);
        }
        if needed > self.scratch_cap {
            let new_cap = needed.next_power_of_two().min(MAX_MESSAGE_BYTES + 1);
            let alloc = self.api.alloc(&mut self.store)?;
            let new_ptr = alloc.call(&mut self.store, new_cap as u32)?;
            if new_ptr == 0 {
                bail!("QuickJS-NG scratch allocation failed (out of memory)");
            }
            let free = self.api.free(&mut self.store)?;
            free.call(&mut self.store, self.scratch_ptr)?;
            self.scratch_ptr = new_ptr;
            self.scratch_cap = new_cap;
        }
        let dst = self.memory.data_mut(&mut self.store);
        let start = self.scratch_ptr as usize;
        dst[start..start + bytes.len()].copy_from_slice(bytes);
        dst[start + bytes.len()] = 0;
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
            let _ = self.api.qjs_clear_outputs.call(&mut self.store, ());
            bail!("JS error: {err}");
        }
        Ok(())
    }

    fn dispatch_raw(&mut self, json_bytes: &[u8], now_ms: f64) -> wasmtime::Result<()> {
        let (ptr, len) = self.write_scratch_nul(json_bytes)?;
        let dispatch = self.api.dispatch(&mut self.store)?;
        let rc = dispatch.call(&mut self.store, (ptr, len, now_ms))?;
        if rc != 0 {
            let err = self.read_last_error()?;
            let _ = self.api.qjs_clear_outputs.call(&mut self.store, ());
            bail!("JS dispatch error: {err}");
        }
        Ok(())
    }

    fn read_header(&self) -> wasmtime::Result<[u32; 10]> {
        let mem = self.memory.data(&self.store);
        let end = self
            .res_ptr
            .checked_add(HOST_RESULT_BYTES)
            .ok_or_else(|| format_err!("host result header out of bounds"))?;
        let raw = mem
            .get(self.res_ptr..end)
            .ok_or_else(|| format_err!("host result header out of bounds"))?;
        let mut words = [0u32; 10];
        for (i, chunk) in raw.chunks_exact(4).enumerate() {
            words[i] = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        Ok(words)
    }

    fn read_last_error(&self) -> wasmtime::Result<String> {
        let [_, _, _, _, _, _, err_ptr, err_len, _, _] = self.read_header()?;
        if err_ptr == 0 || err_len == 0 {
            return Ok("unknown QuickJS-NG error".into());
        }
        let len = (err_len as usize).min(4096);
        let mem = self.memory.data(&self.store);
        let start = err_ptr as usize;
        let end = start
            .checked_add(len)
            .ok_or_else(|| format_err!("error string out of bounds"))?;
        let slice = mem
            .get(start..end)
            .ok_or_else(|| format_err!("error string out of bounds"))?;
        Ok(String::from_utf8_lossy(slice).into_owned())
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

        fn mem_slice<'a>(
            mem: &'a [u8],
            ptr: u32,
            len: u32,
            over_budget_msg: &str,
        ) -> wasmtime::Result<Option<&'a [u8]>> {
            if len == 0 {
                return Ok(None);
            }
            let len = len as usize;
            if len > MAX_MESSAGE_BYTES {
                bail!("{over_budget_msg}");
            }
            let start = ptr as usize;
            let end = start
                .checked_add(len)
                .ok_or_else(|| format_err!("plugin output slice out of bounds"))?;
            let slice = mem
                .get(start..end)
                .ok_or_else(|| format_err!("plugin output slice out of bounds"))?;
            Ok(Some(slice))
        }

        // Borrow linear memory slices directly for single-pass decoding, then release C buffers.
        let decoded = (|| -> wasmtime::Result<(BTreeMap<String, Option<PluginBindingValue>>, Vec<crate::CanvasBuffer>, MetaEnvelope)> {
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
                Some(slice) => serde_json::from_slice::<ValidatedStateDiff>(slice)?.0,
                None => BTreeMap::new(),
            };

            // 2. Packed binary DrawCommand canvas buffers decoded & validated in one pass.
            let canvases = match canvas_slice {
                Some(slice) => decode_canvas_buffers(slice).map_err(|e| format_err!("{e}"))?,
                None => Vec::new(),
            };

            // 3. Meta (commands, logs) decoded and validated in one pass.
            let meta = match meta_slice {
                Some(slice) => serde_json::from_slice::<MetaEnvelope>(slice)?,
                None => MetaEnvelope::default(),
            };
            Ok((state_diff, canvases, meta))
        })();

        if diff_len != 0 || canvas_len != 0 || meta_len != 0 {
            if decoded.is_err() {
                let _ = self.api.qjs_clear_outputs.call(&mut self.store, ());
            } else {
                self.api.qjs_clear_outputs.call(&mut self.store, ())?;
            }
        }

        let (state_diff, canvases, meta) = decoded?;

        if let Some(commands) = &meta.commands {
            validate_commands(commands).map_err(|e| format_err!("{e}"))?;
        }
        validate_logs(&meta.logs).map_err(|e| format_err!("{e}"))?;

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
