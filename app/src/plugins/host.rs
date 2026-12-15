//! In-process QuickJS-NG plugin host and bounded data snapshots.

use nanatype_plugins::{BroadcastReport, EventError, PluginScheduler, PluginSpec, ScriptResponse};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Answer a plugin's async data requests from one reviewed snapshot, by value.
pub fn data_answer(data: Arc<nanatype_theme::DataAccess>) -> nanatype_plugins::DataAnswer {
    Arc::new(
        move |request| match data.answer(&request.id, &request.query) {
            Ok(value) => nanatype_plugins::DataReply {
                token: request.token,
                value: Some(value),
                error: None,
            },
            Err(error) => nanatype_plugins::DataReply::error(request.token, error),
        },
    )
}

/// Pre-populate synchronous snapshots for `useData(id)` from declared `text`/`json` reads.
pub fn initial_snapshots(data: &nanatype_theme::DataAccess) -> BTreeMap<String, serde_json::Value> {
    let mut snapshots = BTreeMap::new();
    let whole = serde_json::json!({"kind": "whole"});
    for disclosure in data.disclosures() {
        if disclosure.format == nanatype_theme::DataFormat::Nthz {
            continue;
        }
        if let Ok(value) = data.answer(&disclosure.reference, &whole) {
            snapshots.insert(disclosure.reference.clone(), value);
        }
    }
    snapshots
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
        data: nanatype_plugins::DataAnswer,
        on_response: impl Fn(u64, ScriptResponse) + Send + Sync + 'static,
    ) -> Result<u64, String> {
        self.ensure_scheduler()?;
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let scheduler = guard.as_ref().expect("scheduler initialized");
        scheduler
            .load_plugin(spec, data, on_response)
            .map_err(|e| e.to_string())
    }

    pub fn unload_plugin(&self, id: &str) {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(scheduler) = guard.as_ref() {
            scheduler.unload_plugin(id);
        }
    }

    pub fn send_event(&self, id: &str, event: serde_json::Value) -> Result<bool, EventError> {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scheduler) = guard.as_ref() else {
            return Err(EventError::Stopped);
        };
        scheduler.send_event(id, event)
    }

    pub fn broadcast(&self, event: serde_json::Value) -> BroadcastReport {
        let guard = self.scheduler.lock().unwrap_or_else(|e| e.into_inner());
        let Some(scheduler) = guard.as_ref() else {
            return BroadcastReport::default();
        };
        scheduler.broadcast(event)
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
        assert_eq!(host.tick(), BroadcastReport::default());

        let (tx, rx) = unbounded();
        let data: nanatype_plugins::DataAnswer =
            Arc::new(|req| nanatype_plugins::DataReply::error(req.token, "unused".to_owned()));
        let spec = PluginSpec::new(
            "test.counter",
            r#"
            const state = reactive({ count: 0 });
            onEvent("line_start", () => { state.count += 1; });
            "#,
        );
        let generation = host
            .load_plugin(spec, data, move |generation, resp| {
                let _ = tx.send((generation, resp));
            })
            .unwrap();
        assert!(generation >= 1);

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

        assert_eq!(
            host.send_event("test.counter", serde_json::json!({"type": "line_start"})),
            Ok(true)
        );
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
        assert_eq!(
            host.send_event("test.counter", serde_json::json!({"type": "line_start"})),
            Err(EventError::Stopped)
        );
    }
}
