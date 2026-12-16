//! In-process QuickJS-NG plugin host and read-only declared data provider.

use nanatype_plugins::{
    BroadcastReport, DataAccess, EventError, HostEvent, PluginScheduler, PluginSpec, ScriptResponse,
};
use std::sync::{Arc, Mutex};

/// Adapter exposing [`nanatype_theme::DataAccess`] synchronously to [`PluginScheduler`].
pub struct ThemeDataAccess(pub Arc<nanatype_theme::DataAccess>);

impl DataAccess for ThemeDataAccess {
    fn answer(&self, id: &str, query: &serde_json::Value) -> Result<serde_json::Value, String> {
        self.0.answer(id, query)
    }

    fn answer_bytes(&self, id: &str, query: &serde_json::Value) -> Result<Vec<u8>, String> {
        self.0.answer_bytes(id, query)
    }
}

/// Lazily started in-process [`PluginScheduler`] host wrapper.
///
/// Leaves zero background threads running while zero script plugins are active.
#[derive(Default)]
pub struct ScriptHost {
    scheduler: Mutex<Option<PluginScheduler>>,
}

impl ScriptHost {
    fn ensure_scheduler(&self) -> Result<(), String> {
        let mut guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(PluginScheduler::new().map_err(|e| e.to_string())?);
        }
        Ok(())
    }

    pub fn load_plugin(
        &self,
        spec: PluginSpec,
        on_response: impl Fn(u64, ScriptResponse) + Send + Sync + 'static,
    ) -> Result<u64, String> {
        self.ensure_scheduler()?;
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let scheduler = guard.as_ref().expect("scheduler initialized");
        scheduler
            .load_plugin(spec, on_response)
            .map_err(|e| e.to_string())
    }

    /// Unload a plugin; when active plugin count reaches 0, retire the scheduler
    /// thread asynchronously without blocking the UI thread.
    pub fn unload_plugin(&self, id: &str) {
        let retired = {
            let mut guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(scheduler) = guard.as_ref() {
                scheduler.unload_plugin(id);
                if scheduler.active_count() == 0 {
                    guard.take()
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(scheduler) = retired {
            scheduler.shutdown_detached();
        }
    }

    pub fn has_scheduler(&self) -> bool {
        self.scheduler
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    pub fn send_event(&self, id: &str, event: &HostEvent) -> Result<bool, EventError> {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scheduler) = guard.as_ref() else {
            return Err(EventError::Stopped);
        };
        scheduler.send_event(id, event)
    }

    pub fn broadcast(&self, event: &HostEvent) -> BroadcastReport {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scheduler) = guard.as_ref() else {
            return BroadcastReport::default();
        };
        scheduler.broadcast(event)
    }

    pub fn broadcast_with_fallback(
        &self,
        primary: &HostEvent,
        fallback: &HostEvent,
    ) -> BroadcastReport {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scheduler) = guard.as_ref() else {
            return BroadcastReport::default();
        };
        scheduler.broadcast_with_fallback(primary, fallback)
    }

    pub fn tick(&self) -> BroadcastReport {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scheduler) = guard.as_ref() else {
            return BroadcastReport::default();
        };
        scheduler.tick()
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use crossbeam_channel::unbounded;
    use std::time::Duration;

    #[test]
    fn lazy_script_host_runs_in_process_and_unloads_cleanly() {
        let host = ScriptHost::default();
        assert!(!host.has_scheduler());
        assert_eq!(host.tick(), BroadcastReport::default());

        let (tx, rx) = unbounded();
        let spec = PluginSpec::new(
            "test.counter",
            r#"
            const state = reactive({ count: 0 });
            onEvent("line_start", () => { state.count += 1; });
            "#,
        );
        let generation = host
            .load_plugin(spec, move |generation, resp| {
                let _ = tx.send((generation, resp));
            })
            .unwrap();
        assert!(generation >= 1);
        assert!(host.has_scheduler());

        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(first.0, generation);
        let first_update = match first.1 {
            ScriptResponse::Update { update, .. } => update,
            ScriptResponse::Ready { .. } => {
                match rx.recv_timeout(Duration::from_secs(5)).unwrap().1 {
                    ScriptResponse::Update { update, .. } => update,
                    other => panic!("unexpected response after Ready: {other:?}"),
                }
            }
            other => panic!("unexpected initial response: {other:?}"),
        };
        assert_eq!(
            first_update
                .state_diff
                .get("count")
                .and_then(|v| v.as_ref()),
            Some(&nanatype_plugins::PluginBindingValue::Number(0.0))
        );

        let line_event = HostEvent::LineStart {
            id: 1,
            text: String::new(),
            markup: String::new(),
            speaker: String::new(),
        };
        assert_eq!(host.send_event("test.counter", &line_event), Ok(true));
        let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        match second.1 {
            ScriptResponse::Update { update, .. } => {
                assert_eq!(
                    update.state_diff.get("count").and_then(|v| v.as_ref()),
                    Some(&nanatype_plugins::PluginBindingValue::Number(1.0))
                );
            }
            other => panic!("unexpected event response: {other:?}"),
        }

        host.unload_plugin("test.counter");
        assert!(
            !host.has_scheduler(),
            "scheduler thread must shut down when count hits 0"
        );
        assert_eq!(
            host.send_event("test.counter", &line_event),
            Err(EventError::Stopped)
        );
    }
}
