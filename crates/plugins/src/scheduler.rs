//! Single dedicated background plugin scheduler thread with pre-queue
//! EventMask filtering, 1 Hz tick clamping, idle GC, and per-package circuit breakers.

use crate::{
    DEFAULT_CIRCUIT_BREAKER_THRESHOLD, DEFAULT_MEMORY_LIMIT_BYTES, DataAnswer, DataReply,
    EventError, EventMask, MAX_DATA_ROUNDS, MAX_MESSAGE_BYTES, MAX_QUEUED_EVENTS, ScriptResponse,
    TICK_INTERVAL_MS, bound_replies,
    runtime::{Dispatch, JsSandbox, SandboxConfig, classify_error},
};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const IDLE_GC_DELAY: Duration = Duration::from_secs(2);

pub type ResponseCallback = Arc<dyn Fn(u64, ScriptResponse) + Send + Sync>;

/// Specification for loading a script plugin onto the scheduler.
#[derive(Debug, Clone)]
pub struct PluginSpec {
    pub id: String,
    pub source: String,
    /// Optional linear memory cap in bytes (default 8 MiB, max 16 MiB).
    pub memory_limit_bytes: Option<usize>,
    /// Pre-populated host data snapshots readable synchronously via `useData`.
    pub snapshots: BTreeMap<String, serde_json::Value>,
    /// Consecutive Fuel/Epoch/OOM failures before tripping the circuit breaker.
    pub circuit_breaker_threshold: Option<u32>,
    /// Optional per-dispatch fuel override.
    pub fuel_limit: Option<u64>,
    /// Optional 2 ms epoch tick deadline override.
    pub epoch_deadline_ticks: Option<u64>,
}

impl PluginSpec {
    pub fn new(id: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            source: source.into(),
            memory_limit_bytes: None,
            snapshots: BTreeMap::new(),
            circuit_breaker_threshold: None,
            fuel_limit: None,
            epoch_deadline_ticks: None,
        }
    }
}

/// Summary of a broadcast call, showing how many plugins received vs skipped the event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BroadcastReport {
    pub enqueued: usize,
    pub skipped_by_mask: usize,
    pub busy: usize,
    pub circuit_open: usize,
}

#[derive(Debug)]
struct SlotHandle {
    generation: AtomicU64,
    subscribed_mask: AtomicU64,
    queued: AtomicUsize,
    circuit_open: AtomicBool,
    stopped: AtomicBool,
    last_tick_ms: AtomicU64,
}

impl SlotHandle {
    fn new(generation: u64) -> Self {
        Self {
            generation: AtomicU64::new(generation),
            subscribed_mask: AtomicU64::new(0),
            queued: AtomicUsize::new(0),
            circuit_open: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            last_tick_ms: AtomicU64::new(0),
        }
    }
}

struct QueuedDecrease<'a>(&'a SlotHandle);
impl Drop for QueuedDecrease<'_> {
    fn drop(&mut self) {
        self.0.queued.fetch_sub(1, Ordering::AcqRel);
    }
}

enum SchedulerCmd {
    Load {
        generation: u64,
        spec: PluginSpec,
        data: DataAnswer,
        on_response: ResponseCallback,
        handle: Arc<SlotHandle>,
    },
    Event {
        id: String,
        generation: u64,
        event: serde_json::Value,
        handle: Arc<SlotHandle>,
    },
    Unload {
        id: String,
    },
    Shutdown,
}

struct PluginSlot {
    generation: u64,
    handle: Arc<SlotHandle>,
    vm: Option<JsSandbox>,
    data: DataAnswer,
    on_response: ResponseCallback,
    breaker_threshold: u32,
    consecutive_failures: u32,
    dirty_gc: bool,
}

/// Single dedicated background scheduler owning all active QuickJS-NG plugin `Store`s.
pub struct PluginScheduler {
    tx: Sender<SchedulerCmd>,
    slots: Arc<Mutex<HashMap<String, Arc<SlotHandle>>>>,
    next_generation: AtomicU64,
    thread: Option<JoinHandle<()>>,
}

impl PluginScheduler {
    pub fn new() -> std::io::Result<Self> {
        let (tx, rx) = unbounded();
        let slots = Arc::new(Mutex::new(HashMap::new()));
        let thread = std::thread::Builder::new()
            .name("plugin-scheduler".into())
            .spawn(move || scheduler_loop(rx))?;
        Ok(Self {
            tx,
            slots,
            next_generation: AtomicU64::new(1),
            thread: Some(thread),
        })
    }

    /// Load (or reload) a plugin on the background scheduler thread.
    pub fn load_plugin(
        &self,
        spec: PluginSpec,
        data: DataAnswer,
        on_response: impl Fn(u64, ScriptResponse) + Send + Sync + 'static,
    ) -> Result<u64, EventError> {
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let handle = Arc::new(SlotHandle::new(generation));
        {
            let mut map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(prev) = map.insert(spec.id.clone(), handle.clone()) {
                prev.stopped.store(true, Ordering::Release);
            }
        }
        self.tx
            .send(SchedulerCmd::Load {
                generation,
                spec,
                data,
                on_response: Arc::new(on_response),
                handle,
            })
            .map_err(|_| EventError::Stopped)?;
        Ok(generation)
    }

    /// Unload a plugin and drop its `Store` immediately.
    pub fn unload_plugin(&self, id: &str) {
        let removed = {
            let mut map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.remove(id)
        };
        if let Some(handle) = removed {
            handle.stopped.store(true, Ordering::Release);
        }
        let _ = self.tx.send(SchedulerCmd::Unload { id: id.to_owned() });
    }

    /// Query the current subscribed [`EventMask`] of a loaded plugin.
    pub fn subscribed_events(&self, id: &str) -> Option<EventMask> {
        let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let handle = map.get(id)?;
        if handle.stopped.load(Ordering::Acquire) {
            return None;
        }
        Some(EventMask(handle.subscribed_mask.load(Ordering::Acquire)))
    }

    /// Whether a plugin's circuit breaker is currently open (unloaded due to repeated faults).
    pub fn is_circuit_open(&self, id: &str) -> bool {
        let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        map.get(id)
            .is_some_and(|h| h.circuit_open.load(Ordering::Acquire))
    }

    /// Send an event to one plugin. Returns `Ok(true)` if enqueued, `Ok(false)` if
    /// skipped before entering the scheduler queue because `EventMask` did not match.
    pub fn send_event(&self, id: &str, event: serde_json::Value) -> Result<bool, EventError> {
        let handle = {
            let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.get(id).cloned().ok_or(EventError::Stopped)?
        };
        self.enqueue_for_handle(id, &handle, event)
    }

    /// Broadcast an event to all active plugins, filtering each via `EventMask`
    /// before pushing onto the scheduler queue.
    pub fn broadcast(&self, event: serde_json::Value) -> BroadcastReport {
        let targets: Vec<(String, Arc<SlotHandle>)> = {
            let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        let mut report = BroadcastReport::default();
        for (id, handle) in targets {
            match self.enqueue_for_handle(&id, &handle, event.clone()) {
                Ok(true) => report.enqueued += 1,
                Ok(false) => report.skipped_by_mask += 1,
                Err(EventError::Busy) => report.busy += 1,
                Err(EventError::CircuitOpen) => report.circuit_open += 1,
                Err(EventError::Stopped | EventError::TooLarge) => {}
            }
        }
        report
    }

    /// Trigger a 1 Hz `tick` broadcast; calls within `< 1000 ms` of the last tick
    /// for a plugin are dropped before entering the scheduler queue.
    pub fn tick(&self) -> BroadcastReport {
        self.broadcast(serde_json::json!({ "type": "tick" }))
    }

    /// Push updated host snapshots (`data_snapshot` event) to a running plugin.
    pub fn deliver_snapshots(
        &self,
        id: &str,
        snapshots: BTreeMap<String, serde_json::Value>,
    ) -> Result<(), EventError> {
        let handle = {
            let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.get(id).cloned().ok_or(EventError::Stopped)?
        };
        self.enqueue_bypass_mask(
            id,
            &handle,
            serde_json::json!({
                "type": "data_snapshot",
                "snapshots": snapshots,
            }),
        )
    }

    fn enqueue_for_handle(
        &self,
        id: &str,
        handle: &Arc<SlotHandle>,
        event: serde_json::Value,
    ) -> Result<bool, EventError> {
        if handle.stopped.load(Ordering::Acquire) {
            return Err(EventError::Stopped);
        }
        if handle.circuit_open.load(Ordering::Acquire) {
            return Err(EventError::CircuitOpen);
        }

        let event_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let mask = EventMask(handle.subscribed_mask.load(Ordering::Acquire));
        if event_type != "data_snapshot" && !mask.matches(event_type) {
            return Ok(false);
        }

        if event_type == "tick" {
            let now_ms = unix_now_ms();
            let last = handle.last_tick_ms.load(Ordering::Acquire);
            if last != 0 && now_ms.saturating_sub(last) < TICK_INTERVAL_MS {
                return Ok(false);
            }
            if handle
                .last_tick_ms
                .compare_exchange(last, now_ms, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return Ok(false);
            }
        }

        self.enqueue_bypass_mask(id, handle, event)?;
        Ok(true)
    }

    fn enqueue_bypass_mask(
        &self,
        id: &str,
        handle: &Arc<SlotHandle>,
        event: serde_json::Value,
    ) -> Result<(), EventError> {
        if handle.stopped.load(Ordering::Acquire) {
            return Err(EventError::Stopped);
        }
        if handle.circuit_open.load(Ordering::Acquire) {
            return Err(EventError::CircuitOpen);
        }
        let encoded_len = serde_json::to_vec(&event)
            .map_err(|_| EventError::TooLarge)?
            .len();
        if encoded_len > MAX_MESSAGE_BYTES / 2 {
            return Err(EventError::TooLarge);
        }
        let prev = handle
            .queued
            .try_update(Ordering::AcqRel, Ordering::Acquire, |q| {
                (q < MAX_QUEUED_EVENTS).then_some(q + 1)
            })
            .map_err(|_| EventError::Busy)?;
        let _ = prev;
        let generation = handle.generation.load(Ordering::Acquire);
        if self
            .tx
            .send(SchedulerCmd::Event {
                id: id.to_owned(),
                generation,
                event,
                handle: handle.clone(),
            })
            .is_err()
        {
            handle.queued.fetch_sub(1, Ordering::AcqRel);
            return Err(EventError::Stopped);
        }
        Ok(())
    }
}

impl Drop for PluginScheduler {
    fn drop(&mut self) {
        let _ = self.tx.send(SchedulerCmd::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn scheduler_loop(rx: Receiver<SchedulerCmd>) {
    let mut slots: HashMap<String, PluginSlot> = HashMap::new();
    let mut any_dirty_gc = false;

    loop {
        let cmd = if any_dirty_gc {
            match rx.recv_timeout(IDLE_GC_DELAY) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Timeout) => {
                    for slot in slots.values_mut() {
                        if slot.dirty_gc
                            && let Some(vm) = slot.vm.as_mut()
                        {
                            let _ = vm.run_gc();
                            slot.dirty_gc = false;
                        }
                    }
                    any_dirty_gc = false;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            }
        };

        match cmd {
            SchedulerCmd::Shutdown => break,
            SchedulerCmd::Unload { id } => {
                slots.remove(&id);
            }
            SchedulerCmd::Load {
                generation,
                spec,
                data,
                on_response,
                handle,
            } => {
                if handle.stopped.load(Ordering::Acquire) {
                    continue;
                }
                let started = Instant::now();
                let mut cfg = SandboxConfig {
                    memory_limit_bytes: spec
                        .memory_limit_bytes
                        .unwrap_or(DEFAULT_MEMORY_LIMIT_BYTES),
                    snapshots: spec.snapshots,
                    ..Default::default()
                };
                if let Some(fuel) = spec.fuel_limit {
                    cfg.fuel_limit = fuel;
                }
                if let Some(ticks) = spec.epoch_deadline_ticks {
                    cfg.epoch_deadline_ticks = ticks;
                }
                let breaker_threshold = spec
                    .circuit_breaker_threshold
                    .unwrap_or(DEFAULT_CIRCUIT_BREAKER_THRESHOLD)
                    .max(1);

                match JsSandbox::with_config(&spec.source, cfg) {
                    Ok(mut vm) => {
                        let startup_us = started.elapsed().as_micros() as u64;
                        nanatype_diag::report!(crate::diag::RUNTIME_READY, startup_us = startup_us; "plugin runtime ready");
                        let mask = vm.subscribed_events();
                        handle.subscribed_mask.store(mask.0, Ordering::Release);

                        let initial = vm.take_initial_dispatch();
                        let mut slot = PluginSlot {
                            generation,
                            handle: handle.clone(),
                            vm: Some(vm),
                            data,
                            on_response,
                            breaker_threshold,
                            consecutive_failures: 0,
                            dirty_gc: true,
                        };
                        any_dirty_gc = true;
                        (slot.on_response)(
                            generation,
                            ScriptResponse::Ready {
                                subscribed_events: mask,
                            },
                        );

                        let startup_result = (|| -> wasmtime::Result<Option<Dispatch>> {
                            let mut combined = match initial {
                                Some(init_dispatch) => {
                                    Some(resolve_data_rounds(&mut slot, init_dispatch)?)
                                }
                                None => None,
                            };
                            if slot
                                .vm
                                .as_ref()
                                .is_some_and(|vm| vm.subscribed_events().matches("init"))
                            {
                                let init_event = slot
                                    .vm
                                    .as_mut()
                                    .ok_or_else(|| wasmtime::format_err!("plugin unloaded"))?
                                    .dispatch(&serde_json::json!({ "type": "init" }))?;
                                let resolved = resolve_data_rounds(&mut slot, init_event)?;
                                combined = Some(match combined {
                                    Some(prev) => merge_dispatches(prev, resolved),
                                    None => resolved,
                                });
                            }
                            Ok(combined)
                        })();

                        match startup_result {
                            Ok(Some(final_dispatch)) => {
                                handle.subscribed_mask.store(
                                    final_dispatch.update.subscribed_events.0,
                                    Ordering::Release,
                                );
                                (slot.on_response)(
                                    generation,
                                    ScriptResponse::Update {
                                        update: final_dispatch.update,
                                        requests: final_dispatch.requests,
                                        logs: final_dispatch.logs,
                                        dropped_logs: final_dispatch.dropped_logs,
                                    },
                                );
                            }
                            Ok(None) => {}
                            Err(err) => {
                                handle_slot_error(&mut slot, err, 0);
                            }
                        }
                        slots.insert(spec.id, slot);
                    }
                    Err(err) => {
                        let message = format!("{err:#}");
                        nanatype_diag::report!(crate::diag::RUNTIME_FAILED, stage = 0u64; "{message}");
                        let kind = classify_error(&err);
                        let circuit_open = kind.trips_circuit_breaker() && breaker_threshold <= 1;
                        if circuit_open {
                            handle.circuit_open.store(true, Ordering::Release);
                        }
                        on_response(
                            generation,
                            ScriptResponse::Error {
                                message,
                                circuit_open,
                            },
                        );
                    }
                }
            }
            SchedulerCmd::Event {
                id,
                generation,
                event,
                handle,
            } => {
                let _guard = QueuedDecrease(&handle);
                if handle.stopped.load(Ordering::Acquire)
                    || handle.circuit_open.load(Ordering::Acquire)
                {
                    continue;
                }
                let Some(slot) = slots.get_mut(&id) else {
                    continue;
                };
                if slot.generation != generation {
                    continue;
                }
                let Some(vm) = slot.vm.as_mut() else {
                    continue;
                };
                match vm.dispatch(&event) {
                    Ok(dispatch) => {
                        slot.dirty_gc = true;
                        any_dirty_gc = true;
                        match resolve_data_rounds(slot, dispatch) {
                            Ok(final_dispatch) => {
                                slot.consecutive_failures = 0;
                                handle.subscribed_mask.store(
                                    final_dispatch.update.subscribed_events.0,
                                    Ordering::Release,
                                );
                                (slot.on_response)(
                                    generation,
                                    ScriptResponse::Update {
                                        update: final_dispatch.update,
                                        requests: final_dispatch.requests,
                                        logs: final_dispatch.logs,
                                        dropped_logs: final_dispatch.dropped_logs,
                                    },
                                );
                            }
                            Err(err) => handle_slot_error(slot, err, 1),
                        }
                    }
                    Err(err) => handle_slot_error(slot, err, 1),
                }
            }
        }
    }
}

fn append_logs(
    logs: &mut Vec<crate::PluginLog>,
    dropped_logs: &mut u32,
    mut incoming: Vec<crate::PluginLog>,
    incoming_dropped: u32,
) {
    if logs.len() < crate::MAX_LOG_LINES {
        let room = crate::MAX_LOG_LINES - logs.len();
        let extra = incoming.len().saturating_sub(room) as u32;
        logs.extend(incoming.drain(..).take(room));
        *dropped_logs += extra + incoming_dropped;
    } else {
        *dropped_logs += incoming.len() as u32 + incoming_dropped;
    }
}

fn merge_dispatches(mut base: Dispatch, mut next: Dispatch) -> Dispatch {
    base.update.state_diff.extend(next.update.state_diff);
    if !next.update.canvases.is_empty() {
        base.update
            .canvases
            .retain(|c| !next.update.canvases.iter().any(|n| n.id == c.id));
        base.update.canvases.extend(next.update.canvases);
    }
    if next.update.commands.is_some() {
        base.update.commands = next.update.commands;
    }
    base.update.subscribed_events = next.update.subscribed_events;
    base.requests = next.requests;
    append_logs(
        &mut base.logs,
        &mut base.dropped_logs,
        std::mem::take(&mut next.logs),
        next.dropped_logs,
    );
    base
}

fn resolve_data_rounds(
    slot: &mut PluginSlot,
    mut dispatch: Dispatch,
) -> wasmtime::Result<Dispatch> {
    let mut accumulated_state = dispatch.update.state_diff.clone();
    let mut accumulated_canvases = dispatch.update.canvases.clone();
    let mut accumulated_commands = dispatch.update.commands.clone();
    let mut logs = std::mem::take(&mut dispatch.logs);
    let mut dropped_logs = dispatch.dropped_logs;

    for _ in 0..MAX_DATA_ROUNDS {
        if dispatch.requests.is_empty() {
            break;
        }
        let replies: Vec<DataReply> = dispatch
            .requests
            .iter()
            .map(|req| (slot.data)(req))
            .collect();
        let bounded = bound_replies(replies);
        let vm = slot
            .vm
            .as_mut()
            .ok_or_else(|| wasmtime::format_err!("plugin unloaded"))?;
        dispatch = vm.deliver(&bounded)?;

        for (k, v) in std::mem::take(&mut dispatch.update.state_diff) {
            accumulated_state.insert(k, v);
        }
        if !dispatch.update.canvases.is_empty() {
            accumulated_canvases = std::mem::take(&mut dispatch.update.canvases);
        }
        if dispatch.update.commands.is_some() {
            accumulated_commands = dispatch.update.commands.take();
        }
        append_logs(
            &mut logs,
            &mut dropped_logs,
            std::mem::take(&mut dispatch.logs),
            dispatch.dropped_logs,
        );
    }

    dispatch.update.state_diff = accumulated_state;
    dispatch.update.canvases = accumulated_canvases;
    dispatch.update.commands = accumulated_commands;
    dispatch.logs = logs;
    dispatch.dropped_logs = dropped_logs;
    Ok(dispatch)
}

fn handle_slot_error(slot: &mut PluginSlot, err: wasmtime::Error, stage: u64) {
    let message = format!("{err:#}");
    let kind = classify_error(&err);
    nanatype_diag::report!(crate::diag::SCRIPT_ERROR; "{}", message);

    if kind.trips_circuit_breaker() {
        slot.consecutive_failures += 1;
        if slot.consecutive_failures >= slot.breaker_threshold {
            // Unload ONLY this package's Store; other packages keep running.
            slot.vm = None;
            slot.handle.circuit_open.store(true, Ordering::Release);
            nanatype_diag::report!(
                crate::diag::CIRCUIT_OPEN,
                failures = slot.consecutive_failures as u64;
                "{message}"
            );
            (slot.on_response)(
                slot.generation,
                ScriptResponse::CircuitBroken {
                    failures: slot.consecutive_failures,
                    reason: message,
                },
            );
            return;
        }
    } else {
        let _ = stage;
    }

    (slot.on_response)(
        slot.generation,
        ScriptResponse::Error {
            message,
            circuit_open: false,
        },
    );
}
