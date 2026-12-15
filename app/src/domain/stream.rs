//! Stream widgets the streamer drives (a counter, a countdown, a to-do
//! list), dictated captions and the OBS scene, read by `stream.*` bindings.

use std::sync::Arc;

/// One line of the to-do list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TodoScene {
    pub text: String,
    pub done: bool,
}

/// A countdown the streamer starts, pauses and resets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Countdown {
    pub label: String,
    /// Its full length.
    pub total_ms: u64,
    /// Unix milliseconds it reaches zero, while running.
    pub ends_ms: Option<u64>,
    /// What is left while paused (the full length before it starts).
    pub left_ms: u64,
    /// It was started since the last reset.
    pub started: bool,
}

impl Countdown {
    pub fn remaining_ms(&self, now_unix_ms: u64) -> u64 {
        match self.ends_ms {
            Some(end) => end.saturating_sub(now_unix_ms),
            None => self.left_ms,
        }
    }

    pub fn running(&self, now_unix_ms: u64) -> bool {
        self.ends_ms.is_some_and(|end| end > now_unix_ms)
    }

    pub fn done(&self, now_unix_ms: u64) -> bool {
        self.started && self.remaining_ms(now_unix_ms) == 0
    }

    /// What is left, from 1 (full) down to 0.
    pub fn progress(&self, now_unix_ms: u64) -> f64 {
        if self.total_ms == 0 {
            return 0.0;
        }
        self.remaining_ms(now_unix_ms) as f64 / self.total_ms as f64
    }

    /// Start, pause or resume; a finished countdown starts over.
    pub fn toggle(&mut self, now_unix_ms: u64) {
        if self.done(now_unix_ms) || (!self.started && self.left_ms == 0) {
            self.ends_ms = None;
            self.left_ms = self.total_ms;
        }
        match self.ends_ms.take() {
            Some(end) => self.left_ms = end.saturating_sub(now_unix_ms),
            None if self.left_ms > 0 => {
                self.ends_ms = Some(now_unix_ms + self.left_ms);
                self.started = true;
            }
            None => {}
        }
    }

    pub fn reset(&mut self) {
        self.ends_ms = None;
        self.left_ms = self.total_ms;
        self.started = false;
    }

    /// A new length: a countdown not yet started takes it at once.
    pub fn set_total(&mut self, total_ms: u64) {
        if self.total_ms == total_ms {
            return;
        }
        self.total_ms = total_ms;
        if !self.started {
            self.left_ms = total_ms;
        }
    }
}

/// Everything `stream.*` reads.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StreamState {
    pub counter_label: String,
    pub counter: i64,
    pub countdown: Countdown,
    pub todos: Arc<Vec<TodoScene>>,
    /// The caption being dictated, or the last one said.
    pub caption: String,
    /// The caption is still being recognised.
    pub caption_partial: bool,
    pub obs_connected: bool,
    /// The OBS program scene, while connected.
    pub obs_scene: String,
}

impl StreamState {
    pub fn todo_done(&self) -> usize {
        self.todos.iter().filter(|t| t.done).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_starts_pauses_resumes_and_restarts_when_done() {
        let mut c = Countdown::default();
        c.set_total(60_000);
        assert_eq!(c.remaining_ms(0), 60_000);
        assert!(!c.done(0));
        c.toggle(1_000);
        assert!(c.running(11_000));
        assert_eq!(c.remaining_ms(11_000), 50_000);
        c.toggle(11_000);
        assert!(!c.running(30_000));
        assert_eq!(c.remaining_ms(30_000), 50_000);
        c.toggle(30_000);
        assert!(c.done(80_000));
        assert_eq!(c.progress(80_000), 0.0);
        c.toggle(90_000);
        assert_eq!(c.remaining_ms(90_000), 60_000);
        c.reset();
        assert!(!c.started);
        c.set_total(10_000);
        assert_eq!(c.left_ms, 10_000);
    }
}
