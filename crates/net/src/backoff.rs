use std::time::Duration;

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
}
