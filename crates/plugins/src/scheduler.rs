//! Single dedicated background plugin scheduler thread with pre-queue
//! EventMask filtering, 1 Hz tick clamping, idle GC, and per-package circuit breakers.

use crate::{
    DEFAULT_CIRCUIT_BREAKER_THRESHOLD, DEFAULT_MEMORY_LIMIT_BYTES, DataAccess, EventError,
    EventMask, HostEvent, MAX_QUEUED_EVENTS, ScriptResponse, TICK_INTERVAL_MS,
    runtime::{
        Dispatch, JsSandbox, SandboxConfig, SandboxError, host_mono_ms, notify_scheduler_started,
        notify_scheduler_stopped,
    },
};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

const IDLE_GC_DELAY: Duration = Duration::from_secs(2);
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

pub type ResponseCallback = Arc<dyn Fn(u64, ScriptResponse) + Send + Sync>;

/// Specification for loading a script plugin onto the scheduler.
#[derive(Clone)]
pub struct PluginSpec {
    pub id: String,
    pub source: String,
    /// Optional linear memory cap in bytes (4 MiB..=16 MiB, default 8 MiB).
    pub memory_limit_bytes: Option<usize>,
    /// Optional read-only data provider queried synchronously by `useData`.
    pub data: Option<Arc<dyn DataAccess>>,
    /// Optional statically declared command IDs allowed for this plugin.
    pub allowed_commands: Option<Vec<String>>,
    /// Consecutive Fuel/Epoch/OOM/Trap failures before tripping the circuit breaker.
    pub circuit_breaker_threshold: Option<u32>,
    /// Optional per-dispatch fuel override.
    pub fuel_limit: Option<u64>,
    /// Optional 2 ms epoch tick deadline override.
    pub epoch_deadline_ticks: Option<u64>,
}

impl fmt::Debug for PluginSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PluginSpec")
            .field("id", &self.id)
            .field("source_len", &self.source.len())
            .field("memory_limit_bytes", &self.memory_limit_bytes)
            .field("has_data", &self.data.is_some())
            .field("allowed_commands", &self.allowed_commands)
            .field("circuit_breaker_threshold", &self.circuit_breaker_threshold)
            .field("fuel_limit", &self.fuel_limit)
            .field("epoch_deadline_ticks", &self.epoch_deadline_ticks)
            .finish()
    }
}

impl PluginSpec {
    pub fn new(id: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            source: source.into(),
            memory_limit_bytes: None,
            data: None,
            allowed_commands: None,
            circuit_breaker_threshold: None,
            fuel_limit: None,
            epoch_deadline_ticks: None,
        }
    }

    fn is_command_allowed(&self, id: &str) -> bool {
        self.allowed_commands
            .as_ref()
            .is_none_or(|allowed| allowed.iter().any(|cmd| cmd == id))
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

enum PendingEvent {
    Single {
        mask: EventMask,
        payload: Arc<[u8]>,
        mono_ms: f64,
        is_tick: bool,
        command_id: Option<String>,
    },
    Fallback {
        primary_mask: EventMask,
        primary_payload: Arc<[u8]>,
        primary_mono: f64,
        primary_is_tick: bool,
        fallback_mask: EventMask,
        fallback_payload: Arc<[u8]>,
        fallback_mono: f64,
        fallback_is_tick: bool,
    },
}

struct SlotHandle {
    generation: AtomicU64,
    initializing: AtomicBool,
    startup: Mutex<Vec<PendingEvent>>,
    subscribed_mask: AtomicU64,
    queued: AtomicUsize,
    circuit_open: AtomicBool,
    stopped: AtomicBool,
    last_tick: Mutex<Option<Instant>>,
}

impl SlotHandle {
    fn new(generation: u64) -> Self {
        Self {
            generation: AtomicU64::new(generation),
            initializing: AtomicBool::new(true),
            startup: Mutex::new(Vec::new()),
            subscribed_mask: AtomicU64::new(0),
            queued: AtomicUsize::new(0),
            circuit_open: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            last_tick: Mutex::new(None),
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
        on_response: ResponseCallback,
        handle: Arc<SlotHandle>,
    },
    Event {
        id: String,
        generation: u64,
        payload: Arc<[u8]>,
        mono_ms: f64,
        command_id: Option<String>,
        handle: Arc<SlotHandle>,
    },
    Unload {
        id: String,
    },
    Shutdown,
}

struct PluginSlot {
    generation: u64,
    spec: PluginSpec,
    handle: Arc<SlotHandle>,
    vm: Option<JsSandbox>,
    on_response: ResponseCallback,
    breaker_threshold: u32,
    consecutive_failures: u32,
    dirty_gc: bool,
}

/// Single dedicated background scheduler owning all active QuickJS-NG plugin `Store`s.
pub struct PluginScheduler {
    tx: Sender<SchedulerCmd>,
    slots: Arc<Mutex<HashMap<String, Arc<SlotHandle>>>>,
    thread: Option<JoinHandle<()>>,
    epoch_registered: bool,
}

impl PluginScheduler {
    pub fn new() -> std::io::Result<Self> {
        let (tx, rx) = unbounded();
        let slots = Arc::new(Mutex::new(HashMap::new()));
        let slots_for_thread = slots.clone();
        notify_scheduler_started();
        let thread = match std::thread::Builder::new()
            .name("plugin-scheduler".into())
            .spawn(move || scheduler_loop(rx, slots_for_thread))
        {
            Ok(thread) => thread,
            Err(err) => {
                notify_scheduler_stopped();
                return Err(err);
            }
        };
        Ok(Self {
            tx,
            slots,
            thread: Some(thread),
            epoch_registered: true,
        })
    }

    /// Number of active plugin slots currently registered.
    pub fn active_count(&self) -> usize {
        self.slots.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Shut down the scheduler thread asynchronously without blocking the UI thread on `join()`.
    pub fn shutdown_detached(mut self) {
        let was_registered = std::mem::replace(&mut self.epoch_registered, false);
        let _ = self.tx.send(SchedulerCmd::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = std::thread::Builder::new()
                .name("plugin-scheduler-stop".into())
                .spawn(move || {
                    let _ = handle.join();
                    if was_registered {
                        notify_scheduler_stopped();
                    }
                });
        } else if was_registered {
            notify_scheduler_stopped();
        }
    }

    /// Load (or reload) a plugin on the background scheduler thread.
    pub fn load_plugin(
        &self,
        spec: PluginSpec,
        on_response: impl Fn(u64, ScriptResponse) + Send + Sync + 'static,
    ) -> Result<u64, EventError> {
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::Relaxed);
        let handle = Arc::new(SlotHandle::new(generation));
        let id = spec.id.clone();
        {
            let mut map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(prev) = map.insert(id.clone(), handle.clone()) {
                prev.stopped.store(true, Ordering::Release);
            }
        }
        if self
            .tx
            .send(SchedulerCmd::Load {
                generation,
                spec,
                on_response: Arc::new(on_response),
                handle: handle.clone(),
            })
            .is_err()
        {
            handle.stopped.store(true, Ordering::Release);
            let mut map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            if map.get(&id).is_some_and(|cur| Arc::ptr_eq(cur, &handle)) {
                map.remove(&id);
            }
            return Err(EventError::Stopped);
        }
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

    /// Send a typed [`HostEvent`] to one plugin. Returns `Ok(true)` if enqueued or buffered during
    /// startup, `Ok(false)` if skipped before entering the scheduler queue because `EventMask` did not match.
    pub fn send_event(&self, id: &str, event: &HostEvent) -> Result<bool, EventError> {
        let handle = {
            let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.get(id).cloned().ok_or(EventError::Stopped)?
        };
        if handle.initializing.load(Ordering::Acquire)
            && let Some(buffered) = try_buffer_single(&handle, event)?
        {
            return Ok(buffered);
        }
        if !can_enqueue(&handle, event)? {
            return Ok(false);
        }
        let payload = event.to_wire_bytes()?;
        let mono_ms = event_mono_ms(event);
        let command_id = command_id_of(event);
        enqueue_payload(&self.tx, id, &handle, payload, mono_ms, command_id)?;
        Ok(true)
    }

    /// Broadcast a typed [`HostEvent`] to all active plugins, filtering each via `EventMask`
    /// FIRST and serializing at most once into shared `Arc<[u8]>` if at least one slot matches.
    pub fn broadcast(&self, event: &HostEvent) -> BroadcastReport {
        let targets: Vec<(String, Arc<SlotHandle>)> = {
            let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        let mut report = BroadcastReport::default();
        let mut serialized: Option<Arc<[u8]>> = None;
        let mono_ms = event_mono_ms(event);
        let command_id = command_id_of(event);

        for (id, handle) in targets {
            if handle.initializing.load(Ordering::Acquire) {
                match buffer_single_cached(
                    &handle,
                    event,
                    &mut serialized,
                    mono_ms,
                    command_id.as_deref(),
                ) {
                    Ok(Some(true)) => {
                        report.enqueued += 1;
                        continue;
                    }
                    Ok(Some(false)) => continue,
                    Ok(None) => {}
                    Err(EventError::Busy) => {
                        report.busy += 1;
                        continue;
                    }
                    Err(EventError::CircuitOpen) => {
                        report.circuit_open += 1;
                        continue;
                    }
                    Err(EventError::Stopped | EventError::TooLarge) => continue,
                }
            }
            match can_enqueue(&handle, event) {
                Ok(true) => {}
                Ok(false) => {
                    report.skipped_by_mask += 1;
                    continue;
                }
                Err(EventError::CircuitOpen) => {
                    report.circuit_open += 1;
                    continue;
                }
                Err(EventError::Stopped | EventError::Busy | EventError::TooLarge) => continue,
            }

            let payload = match &serialized {
                Some(bytes) => bytes.clone(),
                None => match event.to_wire_bytes() {
                    Ok(bytes) => {
                        serialized = Some(bytes.clone());
                        bytes
                    }
                    Err(EventError::TooLarge) => return report,
                    Err(_) => return report,
                },
            };

            match enqueue_payload(&self.tx, &id, &handle, payload, mono_ms, command_id.clone()) {
                Ok(()) => report.enqueued += 1,
                Err(EventError::Busy) => report.busy += 1,
                Err(EventError::CircuitOpen) => report.circuit_open += 1,
                Err(EventError::Stopped | EventError::TooLarge) => {}
            }
        }
        report
    }

    /// Broadcast a primary [`HostEvent`] to plugins subscribed to it, falling back to
    /// `fallback` for plugins subscribed only to `fallback` (never dispatching both to the same slot).
    pub fn broadcast_with_fallback(
        &self,
        primary: &HostEvent,
        fallback: &HostEvent,
    ) -> BroadcastReport {
        let targets: Vec<(String, Arc<SlotHandle>)> = {
            let map = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        let mut report = BroadcastReport::default();
        let mut primary_bytes: Option<Arc<[u8]>> = None;
        let mut fallback_bytes: Option<Arc<[u8]>> = None;
        let primary_mono = event_mono_ms(primary);
        let fallback_mono = event_mono_ms(fallback);

        for (id, handle) in targets {
            if handle.initializing.load(Ordering::Acquire) {
                match buffer_fallback_cached(
                    &handle,
                    primary,
                    &mut primary_bytes,
                    primary_mono,
                    fallback,
                    &mut fallback_bytes,
                    fallback_mono,
                ) {
                    Ok(Some(true)) => {
                        report.enqueued += 1;
                        continue;
                    }
                    Ok(Some(false)) => continue,
                    Ok(None) => {}
                    Err(EventError::Busy) => {
                        report.busy += 1;
                        continue;
                    }
                    Err(EventError::CircuitOpen) => {
                        report.circuit_open += 1;
                        continue;
                    }
                    Err(EventError::Stopped | EventError::TooLarge) => continue,
                }
            }
            let chosen = match can_enqueue(&handle, primary) {
                Ok(true) => Some((primary, &mut primary_bytes, primary_mono)),
                Ok(false) => match can_enqueue(&handle, fallback) {
                    Ok(true) => Some((fallback, &mut fallback_bytes, fallback_mono)),
                    Ok(false) => {
                        report.skipped_by_mask += 1;
                        None
                    }
                    Err(EventError::CircuitOpen) => {
                        report.circuit_open += 1;
                        None
                    }
                    Err(EventError::Stopped | EventError::Busy | EventError::TooLarge) => None,
                },
                Err(EventError::CircuitOpen) => {
                    report.circuit_open += 1;
                    None
                }
                Err(EventError::Stopped | EventError::Busy | EventError::TooLarge) => None,
            };

            let Some((event, slot_cache, mono_ms)) = chosen else {
                continue;
            };
            let payload = match slot_cache {
                Some(bytes) => bytes.clone(),
                None => match event.to_wire_bytes() {
                    Ok(bytes) => {
                        *slot_cache = Some(bytes.clone());
                        bytes
                    }
                    Err(_) => continue,
                },
            };

            match enqueue_payload(
                &self.tx,
                &id,
                &handle,
                payload,
                mono_ms,
                command_id_of(event),
            ) {
                Ok(()) => report.enqueued += 1,
                Err(EventError::Busy) => report.busy += 1,
                Err(EventError::CircuitOpen) => report.circuit_open += 1,
                Err(EventError::Stopped | EventError::TooLarge) => {}
            }
        }
        report
    }

    /// Trigger a rate-limited 1 Hz `tick` broadcast manually; calls within `< 1000 ms` of the last
    /// tick for a plugin are dropped before entering the scheduler queue.
    pub fn tick(&self) -> BroadcastReport {
        self.broadcast(&HostEvent::Tick {
            now_ms: host_mono_ms(),
        })
    }
}

impl Drop for PluginScheduler {
    fn drop(&mut self) {
        let _ = self.tx.send(SchedulerCmd::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        if self.epoch_registered {
            self.epoch_registered = false;
            notify_scheduler_stopped();
        }
    }
}

fn command_id_of(event: &HostEvent) -> Option<String> {
    match event {
        HostEvent::Command { id, .. } => Some(id.clone()),
        _ => None,
    }
}

fn event_mono_ms(event: &HostEvent) -> f64 {
    match event {
        HostEvent::Tick { now_ms } => *now_ms,
        _ => host_mono_ms(),
    }
}

fn try_buffer_single(
    handle: &Arc<SlotHandle>,
    event: &HostEvent,
) -> Result<Option<bool>, EventError> {
    let mut cache = None;
    let command_id = command_id_of(event);
    buffer_single_cached(
        handle,
        event,
        &mut cache,
        event_mono_ms(event),
        command_id.as_deref(),
    )
}

fn buffer_single_cached(
    handle: &Arc<SlotHandle>,
    event: &HostEvent,
    cache: &mut Option<Arc<[u8]>>,
    mono_ms: f64,
    command_id: Option<&str>,
) -> Result<Option<bool>, EventError> {
    let mut startup = handle.startup.lock().unwrap_or_else(|e| e.into_inner());
    if handle.stopped.load(Ordering::Acquire) {
        return Err(EventError::Stopped);
    }
    if handle.circuit_open.load(Ordering::Acquire) {
        return Err(EventError::CircuitOpen);
    }
    if !handle.initializing.load(Ordering::Acquire) {
        return Ok(None);
    }
    if startup.len() >= MAX_QUEUED_EVENTS {
        return Err(EventError::Busy);
    }
    let payload = match cache {
        Some(bytes) => bytes.clone(),
        None => {
            let bytes = event.to_wire_bytes()?;
            *cache = Some(bytes.clone());
            bytes
        }
    };
    startup.push(PendingEvent::Single {
        mask: event.event_mask(),
        payload,
        mono_ms,
        is_tick: matches!(event, HostEvent::Tick { .. }),
        command_id: command_id.map(str::to_owned),
    });
    Ok(Some(true))
}

fn buffer_fallback_cached(
    handle: &Arc<SlotHandle>,
    primary: &HostEvent,
    primary_cache: &mut Option<Arc<[u8]>>,
    primary_mono: f64,
    fallback: &HostEvent,
    fallback_cache: &mut Option<Arc<[u8]>>,
    fallback_mono: f64,
) -> Result<Option<bool>, EventError> {
    let mut startup = handle.startup.lock().unwrap_or_else(|e| e.into_inner());
    if handle.stopped.load(Ordering::Acquire) {
        return Err(EventError::Stopped);
    }
    if handle.circuit_open.load(Ordering::Acquire) {
        return Err(EventError::CircuitOpen);
    }
    if !handle.initializing.load(Ordering::Acquire) {
        return Ok(None);
    }
    if startup.len() >= MAX_QUEUED_EVENTS {
        return Err(EventError::Busy);
    }
    let primary_payload = match primary_cache {
        Some(bytes) => bytes.clone(),
        None => {
            let bytes = primary.to_wire_bytes()?;
            *primary_cache = Some(bytes.clone());
            bytes
        }
    };
    let fallback_payload = match fallback_cache {
        Some(bytes) => bytes.clone(),
        None => {
            let bytes = fallback.to_wire_bytes()?;
            *fallback_cache = Some(bytes.clone());
            bytes
        }
    };
    startup.push(PendingEvent::Fallback {
        primary_mask: primary.event_mask(),
        primary_payload,
        primary_mono,
        primary_is_tick: matches!(primary, HostEvent::Tick { .. }),
        fallback_mask: fallback.event_mask(),
        fallback_payload,
        fallback_mono,
        fallback_is_tick: matches!(fallback, HostEvent::Tick { .. }),
    });
    Ok(Some(true))
}

fn can_enqueue(handle: &Arc<SlotHandle>, event: &HostEvent) -> Result<bool, EventError> {
    if handle.stopped.load(Ordering::Acquire) {
        return Err(EventError::Stopped);
    }
    if handle.circuit_open.load(Ordering::Acquire) {
        return Err(EventError::CircuitOpen);
    }

    let mask = EventMask(handle.subscribed_mask.load(Ordering::Acquire));
    if !mask.matches_mask(event.event_mask()) {
        return Ok(false);
    }

    if matches!(event, HostEvent::Tick { .. }) {
        let now = Instant::now();
        let mut last = handle.last_tick.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = *last
            && now.duration_since(prev) < Duration::from_millis(TICK_INTERVAL_MS)
        {
            return Ok(false);
        }
        *last = Some(now);
    }

    Ok(true)
}

fn enqueue_payload(
    tx: &Sender<SchedulerCmd>,
    id: &str,
    handle: &Arc<SlotHandle>,
    payload: Arc<[u8]>,
    mono_ms: f64,
    command_id: Option<String>,
) -> Result<(), EventError> {
    if handle.stopped.load(Ordering::Acquire) {
        return Err(EventError::Stopped);
    }
    if handle.circuit_open.load(Ordering::Acquire) {
        return Err(EventError::CircuitOpen);
    }
    handle
        .queued
        .try_update(Ordering::AcqRel, Ordering::Acquire, |q| {
            (q < MAX_QUEUED_EVENTS).then_some(q + 1)
        })
        .map_err(|_| EventError::Busy)?;
    let generation = handle.generation.load(Ordering::Acquire);
    if tx
        .send(SchedulerCmd::Event {
            id: id.to_owned(),
            generation,
            payload,
            mono_ms,
            command_id,
            handle: handle.clone(),
        })
        .is_err()
    {
        handle.queued.fetch_sub(1, Ordering::AcqRel);
        return Err(EventError::Stopped);
    }
    Ok(())
}

fn sandbox_config_for(spec: &PluginSpec) -> SandboxConfig {
    let mut cfg = SandboxConfig {
        memory_limit_bytes: spec
            .memory_limit_bytes
            .unwrap_or(DEFAULT_MEMORY_LIMIT_BYTES),
        data: spec.data.clone(),
        allowed_commands: spec.allowed_commands.clone(),
        ..Default::default()
    };
    if let Some(fuel) = spec.fuel_limit {
        cfg.fuel_limit = fuel;
    }
    if let Some(ticks) = spec.epoch_deadline_ticks {
        cfg.epoch_deadline_ticks = ticks;
    }
    cfg
}

fn dispatch_has_payload(d: &Dispatch) -> bool {
    !d.update.state_diff.is_empty()
        || !d.update.canvases.is_empty()
        || d.update.commands.is_some()
        || !d.logs.is_empty()
        || d.dropped_logs > 0
}

fn init_vm_for_slot(spec: &PluginSpec) -> Result<(JsSandbox, Option<Dispatch>), SandboxError> {
    let cfg = sandbox_config_for(spec);
    let mut vm = JsSandbox::with_config(&spec.source, cfg)?;
    let initial = vm.take_initial_dispatch();
    let combined = if vm.subscribed_events().matches_mask(EventMask::INIT) {
        let init_dispatch = vm.dispatch(&HostEvent::Init)?;
        Some(match initial {
            Some(prev) => merge_dispatches(prev, init_dispatch),
            None => init_dispatch,
        })
    } else {
        initial
    };
    Ok((vm, combined.filter(dispatch_has_payload)))
}

fn dispatch_slot_event(
    slot: &mut PluginSlot,
    payload: &[u8],
    mono_ms: f64,
    command_id: Option<&str>,
    gc_deadline: &mut Option<Instant>,
) {
    if let Some(cmd_id) = command_id
        && !slot.spec.is_command_allowed(cmd_id)
    {
        handle_slot_error(
            slot,
            SandboxError::ProtocolViolation(format!(
                "command `{cmd_id}` is not declared by this plugin"
            )),
            1,
        );
        return;
    }
    let mut reinit_dispatch = None;
    if slot.vm.is_none() {
        match init_vm_for_slot(&slot.spec) {
            Ok((vm, initial)) => {
                let mask = initial
                    .as_ref()
                    .map_or_else(|| vm.subscribed_events(), |d| d.update.subscribed_events);
                slot.handle.subscribed_mask.store(mask.0, Ordering::Release);
                slot.vm = Some(vm);
                reinit_dispatch = initial;
            }
            Err(err) => {
                handle_slot_error(slot, err, 0);
                return;
            }
        }
    }
    let Some(vm) = slot.vm.as_mut() else {
        return;
    };
    match vm.dispatch_serialized(payload, mono_ms) {
        Ok(dispatch) => {
            let dispatch = match reinit_dispatch {
                Some(init) => merge_dispatches(init, dispatch),
                None => dispatch,
            };
            slot.dirty_gc = true;
            *gc_deadline = Some(Instant::now() + IDLE_GC_DELAY);
            slot.consecutive_failures = 0;
            slot.handle
                .subscribed_mask
                .store(dispatch.update.subscribed_events.0, Ordering::Release);
            (slot.on_response)(
                slot.generation,
                ScriptResponse::Update {
                    update: dispatch.update,
                    logs: dispatch.logs,
                    dropped_logs: dispatch.dropped_logs,
                },
            );
        }
        Err(err) => {
            if !err.failure_kind().corrupts_vm()
                && let Some(init) = reinit_dispatch
            {
                slot.dirty_gc = true;
                *gc_deadline = Some(Instant::now() + IDLE_GC_DELAY);
                (slot.on_response)(
                    slot.generation,
                    ScriptResponse::Update {
                        update: init.update,
                        logs: init.logs,
                        dropped_logs: init.dropped_logs,
                    },
                );
            }
            handle_slot_error(slot, err, 1);
        }
    }
}

fn accept_tick_slot(handle: &SlotHandle, now: Instant) -> bool {
    let mut last = handle.last_tick.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(prev) = *last
        && now.duration_since(prev) < Duration::from_millis(TICK_INTERVAL_MS)
    {
        return false;
    }
    *last = Some(now);
    true
}

fn dispatch_scheduled_ticks(
    slots: &mut HashMap<String, PluginSlot>,
    now: Instant,
    gc_deadline: &mut Option<Instant>,
) {
    let mono_ms = host_mono_ms();
    let mut tick_bytes: Option<Arc<[u8]>> = None;
    let ids: Vec<String> = slots.keys().cloned().collect();
    for id in ids {
        let Some(slot) = slots.get_mut(&id) else {
            continue;
        };
        if slot.handle.stopped.load(Ordering::Acquire)
            || slot.handle.circuit_open.load(Ordering::Acquire)
        {
            continue;
        }
        let mask = EventMask(slot.handle.subscribed_mask.load(Ordering::Acquire));
        if !mask.matches_mask(EventMask::TICK) || !accept_tick_slot(&slot.handle, now) {
            continue;
        }
        let payload = match &tick_bytes {
            Some(bytes) => bytes.clone(),
            None => match (HostEvent::Tick { now_ms: mono_ms }).to_wire_bytes() {
                Ok(bytes) => {
                    tick_bytes = Some(bytes.clone());
                    bytes
                }
                Err(_) => continue,
            },
        };
        dispatch_slot_event(slot, &payload, mono_ms, None, gc_deadline);
    }
}

fn run_due_timers(
    slots: &mut HashMap<String, PluginSlot>,
    gc_deadline: &mut Option<Instant>,
    tick_deadline: &mut Option<Instant>,
) {
    let now = Instant::now();
    if tick_deadline.is_some_and(|d| now >= d) {
        let next = tick_deadline
            .map(|d| d + Duration::from_millis(TICK_INTERVAL_MS))
            .filter(|&n| n > now)
            .unwrap_or_else(|| now + Duration::from_millis(TICK_INTERVAL_MS));
        *tick_deadline = Some(next);
        dispatch_scheduled_ticks(slots, now, gc_deadline);
    }
    if gc_deadline.is_some_and(|d| Instant::now() >= d) {
        for slot in slots.values_mut() {
            if slot.dirty_gc
                && let Some(vm) = slot.vm.as_mut()
            {
                let _ = vm.run_gc();
                slot.dirty_gc = false;
            }
        }
        *gc_deadline = None;
    }
}

fn scheduler_loop(
    rx: Receiver<SchedulerCmd>,
    slots_map: Arc<Mutex<HashMap<String, Arc<SlotHandle>>>>,
) {
    let mut slots: HashMap<String, PluginSlot> = HashMap::new();
    let mut gc_deadline: Option<Instant> = None;
    let mut tick_deadline: Option<Instant> = None;

    loop {
        let any_tick = slots.values().any(|s| {
            !s.handle.stopped.load(Ordering::Acquire)
                && !s.handle.circuit_open.load(Ordering::Acquire)
                && EventMask(s.handle.subscribed_mask.load(Ordering::Acquire))
                    .matches_mask(EventMask::TICK)
        });
        if any_tick {
            if tick_deadline.is_none() {
                tick_deadline = Some(Instant::now() + Duration::from_millis(TICK_INTERVAL_MS));
            }
        } else {
            tick_deadline = None;
        }

        let next_deadline = match (gc_deadline, tick_deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let cmd = match next_deadline {
            None => match rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            },
            Some(deadline) => {
                let now = Instant::now();
                if now >= deadline {
                    run_due_timers(&mut slots, &mut gc_deadline, &mut tick_deadline);
                    continue;
                }
                match rx.recv_timeout(deadline.saturating_duration_since(now)) {
                    Ok(cmd) => cmd,
                    Err(RecvTimeoutError::Timeout) => {
                        run_due_timers(&mut slots, &mut gc_deadline, &mut tick_deadline);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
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
                on_response,
                handle,
            } => {
                if handle.stopped.load(Ordering::Acquire) {
                    let mut startup = handle.startup.lock().unwrap_or_else(|e| e.into_inner());
                    startup.clear();
                    handle.initializing.store(false, Ordering::Release);
                    continue;
                }
                let started = Instant::now();
                let breaker_threshold = spec
                    .circuit_breaker_threshold
                    .unwrap_or(DEFAULT_CIRCUIT_BREAKER_THRESHOLD)
                    .max(1);

                match init_vm_for_slot(&spec) {
                    Ok((vm, initial_dispatch)) => {
                        let startup_us = started.elapsed().as_micros() as u64;
                        nanatype_diag::report!(crate::diag::RUNTIME_READY, startup_us = startup_us; "plugin runtime ready");
                        let mask = initial_dispatch
                            .as_ref()
                            .map_or_else(|| vm.subscribed_events(), |d| d.update.subscribed_events);

                        let pending = {
                            let mut startup =
                                handle.startup.lock().unwrap_or_else(|e| e.into_inner());
                            if handle.stopped.load(Ordering::Acquire) {
                                startup.clear();
                                handle.initializing.store(false, Ordering::Release);
                                continue;
                            }
                            handle.subscribed_mask.store(mask.0, Ordering::Release);
                            handle.initializing.store(false, Ordering::Release);
                            std::mem::take(&mut *startup)
                        };

                        let mut slot = PluginSlot {
                            generation,
                            spec: spec.clone(),
                            handle: handle.clone(),
                            vm: Some(vm),
                            on_response,
                            breaker_threshold,
                            consecutive_failures: 0,
                            dirty_gc: true,
                        };
                        gc_deadline = Some(Instant::now() + IDLE_GC_DELAY);
                        match initial_dispatch {
                            Some(mut dispatch) => {
                                dispatch.update.subscribed_events = mask;
                                (slot.on_response)(
                                    generation,
                                    ScriptResponse::Update {
                                        update: dispatch.update,
                                        logs: dispatch.logs,
                                        dropped_logs: dispatch.dropped_logs,
                                    },
                                );
                            }
                            None => {
                                (slot.on_response)(
                                    generation,
                                    ScriptResponse::Ready {
                                        subscribed_events: mask,
                                    },
                                );
                            }
                        }

                        for pending_ev in pending {
                            if slot.handle.stopped.load(Ordering::Acquire)
                                || slot.handle.circuit_open.load(Ordering::Acquire)
                            {
                                break;
                            }
                            let cur_mask =
                                EventMask(slot.handle.subscribed_mask.load(Ordering::Acquire));
                            match pending_ev {
                                PendingEvent::Single {
                                    mask: ev_mask,
                                    payload,
                                    mono_ms,
                                    is_tick,
                                    command_id,
                                } => {
                                    if !cur_mask.matches_mask(ev_mask) {
                                        continue;
                                    }
                                    if is_tick && !accept_tick_slot(&slot.handle, Instant::now()) {
                                        continue;
                                    }
                                    dispatch_slot_event(
                                        &mut slot,
                                        &payload,
                                        mono_ms,
                                        command_id.as_deref(),
                                        &mut gc_deadline,
                                    );
                                }
                                PendingEvent::Fallback {
                                    primary_mask,
                                    primary_payload,
                                    primary_mono,
                                    primary_is_tick,
                                    fallback_mask,
                                    fallback_payload,
                                    fallback_mono,
                                    fallback_is_tick,
                                } => {
                                    let chosen = if cur_mask.matches_mask(primary_mask) {
                                        Some((primary_payload, primary_mono, primary_is_tick))
                                    } else if cur_mask.matches_mask(fallback_mask) {
                                        Some((fallback_payload, fallback_mono, fallback_is_tick))
                                    } else {
                                        None
                                    };
                                    if let Some((payload, mono_ms, is_tick)) = chosen {
                                        if is_tick
                                            && !accept_tick_slot(&slot.handle, Instant::now())
                                        {
                                            continue;
                                        }
                                        dispatch_slot_event(
                                            &mut slot,
                                            &payload,
                                            mono_ms,
                                            None,
                                            &mut gc_deadline,
                                        );
                                    }
                                }
                            }
                        }

                        if !slot.handle.stopped.load(Ordering::Acquire) {
                            slots.insert(spec.id, slot);
                        }
                    }
                    Err(err) => {
                        {
                            let mut startup =
                                handle.startup.lock().unwrap_or_else(|e| e.into_inner());
                            startup.clear();
                            handle.initializing.store(false, Ordering::Release);
                        }
                        let message = err.to_string();
                        nanatype_diag::report!(crate::diag::RUNTIME_FAILED, stage = 0u64; "{message}");
                        let kind = err.failure_kind();
                        let circuit_open = kind.trips_circuit_breaker() && breaker_threshold <= 1;
                        if circuit_open {
                            handle.circuit_open.store(true, Ordering::Release);
                        } else {
                            handle.stopped.store(true, Ordering::Release);
                            let mut map = slots_map.lock().unwrap_or_else(|e| e.into_inner());
                            if map
                                .get(&spec.id)
                                .is_some_and(|cur| Arc::ptr_eq(cur, &handle))
                            {
                                map.remove(&spec.id);
                            }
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
                payload,
                mono_ms,
                command_id,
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
                dispatch_slot_event(
                    slot,
                    &payload,
                    mono_ms,
                    command_id.as_deref(),
                    &mut gc_deadline,
                );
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
    append_logs(
        &mut base.logs,
        &mut base.dropped_logs,
        std::mem::take(&mut next.logs),
        next.dropped_logs,
    );
    base
}

fn handle_slot_error(slot: &mut PluginSlot, err: SandboxError, stage: u64) {
    let message = err.to_string();
    let kind = err.failure_kind();
    if kind.corrupts_vm() {
        // Never reuse QuickJS linear memory after OutOfFuel, EpochTimeout, or RuntimeTrap.
        slot.vm = None;
    }
    if kind == crate::FailureKind::RuntimeTrap {
        nanatype_diag::report!(crate::diag::RUNTIME_FAILED, stage = stage; "{message}");
    } else {
        nanatype_diag::report!(crate::diag::SCRIPT_ERROR; "{message}");
    }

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
    }

    (slot.on_response)(
        slot.generation,
        ScriptResponse::Error {
            message,
            circuit_open: false,
        },
    );
}
