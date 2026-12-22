//! Credential-free, launch-scoped observations. Never a task authority.
use super::{atomic::write_atomic, ThreadRuntimeBinding};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Mutex, OnceLock},
    time::Instant,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionObservation {
    pub thread_id: String,
    pub parent_thread_id: Option<String>,
    pub plane: String,
    pub model: Option<String>,
    pub state: String,
    pub last_activity: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteObservation {
    pub state: String,
    pub owner_pid: Option<u32>,
    pub clients: BTreeMap<String, String>,
    pub handshake_observed: bool,
    pub list_observed: bool,
    pub history_observed: bool,
    pub stream_observed: bool,
    pub control_observed: bool,
    pub last_failure_stage: Option<String>,
    pub last_error_code: Option<i64>,
}

/// One step of the bridge's startup and when it finished, counted from the
/// moment the process began serving `app-server`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupStage {
    pub stage: String,
    pub elapsed_ms: u64,
}

static STARTUP_CLOCK: OnceLock<Instant> = OnceLock::new();
static STARTUP_STAGES: Mutex<Vec<StartupStage>> = Mutex::new(Vec::new());
const MAX_STARTUP_STAGES: usize = 32;

/// Records the first time `stage` is reached. Codex Desktop 26.1103 reads its
/// project sidebar once, before the signed-in account is known, so how long
/// the bridge takes to answer Desktop's first requests decides whether the
/// sidebar shows projects; these stages say where that time went.
pub fn startup_mark(stage: &str) {
    let elapsed_ms = STARTUP_CLOCK
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX);
    if let Ok(mut stages) = STARTUP_STAGES.lock() {
        if stages.len() < MAX_STARTUP_STAGES && !stages.iter().any(|known| known.stage == stage) {
            stages.push(StartupStage {
                stage: stage.to_owned(),
                elapsed_ms,
            });
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeObservations {
    pub schema_version: u32,
    pub launch_id: String,
    pub bridge_pid: u32,
    pub updated_at: i64,
    pub freshness: String,
    pub sessions: BTreeMap<String, SessionObservation>,
    pub remote: RemoteObservation,
    #[serde(default)]
    pub startup: Vec<StartupStage>,
}

impl RuntimeObservations {
    pub fn new(launch_id: String) -> Self {
        Self {
            schema_version: 1,
            launch_id,
            bridge_pid: std::process::id(),
            freshness: "current".into(),
            remote: RemoteObservation {
                state: "unavailable".into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    pub fn write(&mut self, path: &Path) -> std::io::Result<()> {
        self.updated_at = chrono::Utc::now().timestamp();
        if let Ok(stages) = STARTUP_STAGES.lock() {
            self.startup.clone_from(&stages);
        }
        write_atomic(path, &serde_json::to_vec(self)?)
    }

    /// Seed durable bindings as `attached`, not as running sessions. A bridge
    /// restart must not make real task ownership disappear from the file,
    /// but a binding alone is not evidence of a currently loaded
    /// thread or active turn.
    pub fn seed_bindings(&mut self, bindings: &[ThreadRuntimeBinding]) {
        for binding in bindings {
            self.sessions
                .entry(binding.thread_id.clone())
                .or_insert_with(|| SessionObservation {
                    thread_id: binding.thread_id.clone(),
                    plane: binding.plane.as_str().into(),
                    model: (!binding.model_id.is_empty()).then(|| binding.model_id.clone()),
                    state: "attached".into(),
                    last_activity: binding.created_at,
                    ..Default::default()
                });
        }
    }

    pub fn observe(&mut self, plane: &str, value: &Value) {
        let params = value.get("params").unwrap_or(&Value::Null);
        let method = value["method"].as_str().unwrap_or_default();
        let thread = params["threadId"]
            .as_str()
            .or_else(|| params.pointer("/thread/id").and_then(Value::as_str))
            .or_else(|| value.pointer("/result/thread/id").and_then(Value::as_str));
        let Some(thread) = thread else { return };
        let row = self
            .sessions
            .entry(thread.to_owned())
            .or_insert_with(|| SessionObservation {
                thread_id: thread.to_owned(),
                plane: plane.into(),
                state: "observed".into(),
                ..Default::default()
            });
        row.last_activity = chrono::Utc::now().timestamp();
        if let Some(model) = value
            .pointer("/result/thread/model")
            .and_then(Value::as_str)
        {
            row.model = Some(model.into());
        }
        match method {
            "turn/started" => row.state = "running".into(),
            "turn/completed" => {
                row.state =
                    if params.pointer("/turn/status").and_then(Value::as_str) == Some("failed") {
                        "failed".into()
                    } else {
                        "idle".into()
                    };
            }
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                row.state = "approval".into()
            }
            "thread/closed" | "thread/unloaded" => row.state = "unloaded".into(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_turn_is_recorded_without_its_content() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("observations.json");
        let mut report = RuntimeObservations::new("launch".into());
        report.observe(
            "official-codex",
            &serde_json::json!({
                "method":"turn/started", "params":{"threadId":"thread-1","input":"SECRET"}
            }),
        );
        report.write(&path).unwrap();
        let bytes = std::fs::read_to_string(&path).unwrap();
        assert!(!bytes.contains("SECRET"));
        assert!(bytes.contains("running"));
    }

    #[test]
    fn durable_bindings_survive_a_bridge_restart_as_attached_not_running() {
        let mut report = RuntimeObservations::new("launch".into());
        report.seed_bindings(&[ThreadRuntimeBinding::new(
            "thread-1",
            super::super::ExecutionPlane::EnhancedCodex,
            "digest",
            "qwen",
            "qwen-model",
            "thread-1",
            42,
        )]);
        let row = &report.sessions["thread-1"];
        assert_eq!(row.state, "attached");
        assert_eq!(row.plane, "enhanced-codex");
        assert_eq!(row.model.as_deref(), Some("qwen-model"));
        assert_eq!(row.last_activity, 42);
    }
}
