//! What the bridge did that nothing else records.
//!
//! Requests it had to refuse or resend, and every change it made to a
//! thread's saved provider. Only method names, thread ids, provider ids and
//! reasons are written -- never prompts, tool output, or authorization.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::atomic::append_line;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum JournalEntry {
    #[serde(rename_all = "camelCase")]
    Rejected {
        at: i64,
        launch_id: String,
        method: String,
        reason: String,
    },
    /// The bridge rewrote a thread's saved provider in Codex's state database.
    /// Kept so every such change can be found and undone.
    #[serde(rename_all = "camelCase")]
    ThreadProviderMoved {
        at: i64,
        launch_id: String,
        thread_id: String,
        from: String,
        to: String,
        database: PathBuf,
    },
}

pub struct BridgeJournal {
    path: PathBuf,
    launch_id: String,
}

impl BridgeJournal {
    pub fn new(path: PathBuf, launch_id: String) -> Self {
        Self { path, launch_id }
    }

    pub fn record_rejected(&mut self, method: &str, reason: impl Into<String>) {
        self.append(JournalEntry::Rejected {
            at: chrono::Utc::now().timestamp(),
            launch_id: self.launch_id.clone(),
            method: method.to_string(),
            reason: reason.into(),
        });
    }

    pub fn record_thread_provider_moved(
        &mut self,
        thread_id: &str,
        from: &str,
        to: &str,
        database: &Path,
    ) {
        self.append(JournalEntry::ThreadProviderMoved {
            at: chrono::Utc::now().timestamp(),
            launch_id: self.launch_id.clone(),
            thread_id: thread_id.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            database: database.to_path_buf(),
        });
    }

    fn append(&self, entry: JournalEntry) {
        if let Ok(line) = serde_json::to_string(&entry) {
            // A journal write must never take the bridge down.
            let _ = append_line(&self.path, &line);
        }
    }

    /// Entry kinds this version does not write are skipped.
    #[cfg(test)]
    pub fn read(path: &Path) -> Vec<JournalEntry> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_round_trip_beside_kinds_written_by_earlier_versions() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("journal.jsonl");
        append_line(
            &path,
            r#"{"kind":"event","at":1,"launchId":"old","event":{"name":"x","fields":{}}}"#,
        )
        .unwrap();
        let mut journal = BridgeJournal::new(path.clone(), "launch-1".into());
        journal.record_rejected("thread/resume", "no saved row");
        journal.record_thread_provider_moved(
            "thread-1",
            "openai",
            "vellum-official",
            Path::new("state_5.sqlite"),
        );
        let entries = BridgeJournal::read(&path);
        assert!(matches!(
            entries.as_slice(),
            [
                JournalEntry::Rejected { .. },
                JournalEntry::ThreadProviderMoved { .. }
            ]
        ));
    }
}
