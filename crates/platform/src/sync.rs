//! Lightweight worker lifecycle, backoff, epoch orchestration, and socket cancellation primitives.

use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Adaptive poll timeout that stays responsive on activity and backs off while idle.
#[derive(Debug, Clone, Copy)]
pub struct AdaptiveIdle {
    min: Duration,
    max: Duration,
    current: Duration,
}

impl AdaptiveIdle {
    pub fn new(min: Duration, max: Duration) -> Self {
        let max = max.max(min);
        Self {
            min,
            max,
            current: min,
        }
    }

    pub fn current(&self) -> Duration {
        self.current
    }

    pub fn reset(&mut self) {
        self.current = self.min;
    }

    pub fn backoff(&mut self) -> Duration {
        self.current = self.current.saturating_mul(2).min(self.max);
        self.current
    }
}

/// Exponential (or fixed, when `base == max`) reconnect delay tracker.
#[derive(Debug, Clone, Copy)]
pub struct ReconnectLoop {
    base: Duration,
    max: Duration,
    failures: u32,
}

impl ReconnectLoop {
    pub fn new(base: Duration, max: Duration) -> Self {
        let max = max.max(base);
        Self {
            base,
            max,
            failures: 0,
        }
    }

    pub fn fixed(delay: Duration) -> Self {
        Self::new(delay, delay)
    }

    pub fn reset(&mut self) {
        self.failures = 0;
    }

    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn next_delay(&mut self) -> Duration {
        self.failures = self.failures.saturating_add(1);
        let shift = self.failures.saturating_sub(1).min(16);
        let factor = 1u32.checked_shl(shift).unwrap_or(u32::MAX);
        self.base.saturating_mul(factor).min(self.max)
    }
}

struct RunningWorker<C, S> {
    config: C,
    state: S,
    stop: Arc<StopSignal>,
}

impl<C, S> Drop for RunningWorker<C, S> {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// Shared epoch-guarded worker handle for single-connection background clients.
pub struct EpochWorker<C, E, S = ()> {
    deliver: Arc<dyn Fn(E) + Send + Sync>,
    epoch: u64,
    running: Option<RunningWorker<C, S>>,
}

impl<C: Clone + PartialEq, E, S> EpochWorker<C, E, S> {
    pub fn new(deliver: impl Fn(E) + Send + Sync + 'static) -> Self {
        Self {
            deliver: Arc::new(deliver),
            epoch: 0,
            running: None,
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn state(&self) -> Option<&S> {
        self.running.as_ref().map(|r| &r.state)
    }

    pub fn config(&self) -> Option<&C> {
        self.running.as_ref().map(|r| &r.config)
    }

    pub fn take_config(&mut self) -> Option<C> {
        self.running.take().map(|r| r.config.clone())
    }

    /// Replace the running worker when `config` differs from the active one.
    /// Drops the previous worker (cancelling its `StopSignal`) before advancing
    /// `epoch` and invoking `on_stop` or `spawn`.
    pub fn set<U: 'static>(
        &mut self,
        config: Option<C>,
        stamp: fn(u64, U) -> E,
        on_stop: impl FnOnce(&Box<dyn Fn(U) + Send>),
        spawn: impl FnOnce(C, Arc<StopSignal>, Box<dyn Fn(U) + Send>) -> S,
    ) where
        E: 'static,
    {
        if self.running.as_ref().map(|r| &r.config) == config.as_ref() {
            return;
        }
        self.running = None;
        self.epoch += 1;
        let deliver = Arc::clone(&self.deliver);
        let epoch = self.epoch;
        let emit: Box<dyn Fn(U) + Send> = Box::new(move |update| deliver(stamp(epoch, update)));
        let Some(config) = config else {
            on_stop(&emit);
            return;
        };
        let stop = StopSignal::new();
        let state = spawn(config.clone(), Arc::clone(&stop), emit);
        self.running = Some(RunningWorker {
            config,
            state,
            stop,
        });
    }
}

/// Cancellation signal shared between a handle thread and a background worker.
pub struct StopSignal {
    stopped: AtomicBool,
    wake: Condvar,
    socket: Mutex<Option<TcpStream>>,
}

/// Clears the active socket slot when dropped so a stopped handle does not hold a closed socket.
pub struct SocketGuard<'a>(&'a StopSignal);

impl Drop for SocketGuard<'_> {
    fn drop(&mut self) {
        *self.0.socket.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Owned [`SocketGuard`] variant for workers holding `&Arc<StopSignal>` across `&mut self` calls.
pub struct OwnedSocketGuard(Arc<StopSignal>);

impl Drop for OwnedSocketGuard {
    fn drop(&mut self) {
        *self.0.socket.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl StopSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            stopped: AtomicBool::new(false),
            wake: Condvar::new(),
            socket: Mutex::new(None),
        })
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        let stream = self
            .socket
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(|s| s.try_clone().ok());
        if let Some(stream) = stream {
            let _ = stream.shutdown(Shutdown::Both);
        }
        self.wake.notify_all();
    }

    pub fn attach(&self, stream: Option<TcpStream>) -> SocketGuard<'_> {
        self.attach_slot(stream);
        SocketGuard(self)
    }

    pub fn attach_owned(self: &Arc<Self>, stream: Option<TcpStream>) -> OwnedSocketGuard {
        self.attach_slot(stream);
        OwnedSocketGuard(Arc::clone(self))
    }

    fn attach_slot(&self, stream: Option<TcpStream>) {
        let mut slot = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_stopped() {
            if let Some(stream) = stream {
                let _ = stream.shutdown(Shutdown::Both);
            }
        } else {
            *slot = stream;
        }
    }

    /// Sleep for `duration`, waking early if cancelled. Returns `true` if stopped.
    pub fn wait(&self, duration: Duration) -> bool {
        let deadline = Instant::now() + duration;
        let mut guard = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        while !self.is_stopped() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let (next, _) = self
                .wake
                .wait_timeout(guard, left)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
        true
    }

    /// Block until [`Self::cancel`] is called.
    pub fn wait_forever(&self) {
        let mut guard = self.socket.lock().unwrap_or_else(|e| e.into_inner());
        while !self.is_stopped() {
            guard = self.wake.wait(guard).unwrap_or_else(|e| e.into_inner());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_idle_doubles_and_resets() {
        let mut idle = AdaptiveIdle::new(Duration::from_millis(20), Duration::from_millis(100));
        assert_eq!(idle.current(), Duration::from_millis(20));
        assert_eq!(idle.backoff(), Duration::from_millis(40));
        assert_eq!(idle.backoff(), Duration::from_millis(80));
        assert_eq!(idle.backoff(), Duration::from_millis(100));
        assert_eq!(idle.backoff(), Duration::from_millis(100));
        idle.reset();
        assert_eq!(idle.current(), Duration::from_millis(20));
    }

    #[test]
    fn reconnect_loop_grows_caps_and_resets() {
        let mut r = ReconnectLoop::new(Duration::from_secs(1), Duration::from_secs(30));
        assert_eq!(r.next_delay(), Duration::from_secs(1));
        assert_eq!(r.next_delay(), Duration::from_secs(2));
        assert_eq!(r.next_delay(), Duration::from_secs(4));
        assert_eq!(r.next_delay(), Duration::from_secs(8));
        assert_eq!(r.next_delay(), Duration::from_secs(16));
        assert_eq!(r.next_delay(), Duration::from_secs(30));
        assert_eq!(r.next_delay(), Duration::from_secs(30));
        r.reset();
        assert_eq!(r.failures(), 0);
        assert_eq!(r.next_delay(), Duration::from_secs(1));
    }

    #[test]
    fn stop_signal_wait_returns_promptly_on_cancel() {
        let stop = StopSignal::new();
        let bg = Arc::clone(&stop);
        let t = std::thread::spawn(move || bg.wait(Duration::from_secs(5)));
        stop.cancel();
        assert!(t.join().unwrap());
    }

    #[test]
    fn epoch_worker_cancels_previous_and_advances_epoch() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        let mut worker = EpochWorker::<u32, (u64, &'static str), Arc<StopSignal>>::new(move |ev| {
            sink.lock().unwrap().push(ev);
        });
        let stamp = |epoch, msg| (epoch, msg);

        worker.set(
            Some(1),
            stamp,
            |_| {},
            |_cfg, stop, emit| {
                emit("started");
                stop
            },
        );
        let first_stop = Arc::clone(worker.state().unwrap());
        assert_eq!(worker.epoch(), 1);
        assert!(!first_stop.is_stopped());

        worker.set(
            None,
            stamp,
            |emit| emit("stopped"),
            |_, _, _| unreachable!(),
        );
        assert!(first_stop.is_stopped());
        assert_eq!(worker.epoch(), 2);
        assert_eq!(
            *events.lock().unwrap(),
            vec![(1, "started"), (2, "stopped")]
        );
    }
}
