//! Durable operation journal, one entry per operation ID.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

use super::machine::UpdatePhase;
use super::write_atomic;
use super::UpdateComponent;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub operation_id: String,
    pub component: UpdateComponent,
    pub phase: UpdatePhase,
    pub target_version: Option<String>,
    pub reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Journal {
    #[serde(deserialize_with = "known_entries")]
    pub entries: Vec<JournalEntry>,
}

/// Drops entries of components this build does not have, so one of them does
/// not make the whole journal unreadable.
fn known_entries<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<JournalEntry>, D::Error> {
    Vec::<serde_json::Value>::deserialize(deserializer)?
        .into_iter()
        .filter(|entry| {
            entry["component"]
                .as_str()
                .is_none_or(|name| UpdateComponent::parse(name).is_some())
        })
        .map(|entry| serde_json::from_value(entry).map_err(serde::de::Error::custom))
        .collect()
}

impl Journal {
    pub fn path(root: &Path) -> PathBuf {
        root.join("updates").join("journal.json")
    }

    pub fn load(root: &Path) -> Self {
        let Ok(bytes) = std::fs::read(Self::path(root)) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        write_atomic(&Self::path(root), &bytes)
    }

    pub fn upsert(&mut self, entry: JournalEntry) {
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|item| item.operation_id == entry.operation_id)
        {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
    }

    pub fn by_id(&self, operation_id: &str) -> Option<&JournalEntry> {
        self.entries
            .iter()
            .find(|entry| entry.operation_id == operation_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_operation_id_is_updated_in_place() {
        let mut journal = Journal::default();
        journal.upsert(JournalEntry {
            operation_id: "op-1".into(),
            component: UpdateComponent::Desktop,
            phase: UpdatePhase::Applying,
            target_version: Some("0.4.0".into()),
            reason: None,
            created_at: 1,
            updated_at: 1,
        });
        journal.upsert(JournalEntry {
            operation_id: "op-1".into(),
            component: UpdateComponent::Desktop,
            phase: UpdatePhase::Applied,
            target_version: Some("0.4.0".into()),
            reason: None,
            created_at: 1,
            updated_at: 2,
        });
        assert_eq!(journal.entries.len(), 1);
        assert_eq!(journal.entries[0].phase, UpdatePhase::Applied);
    }

    #[test]
    fn entries_of_unknown_components_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = Journal::path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"entries":[
                {"operationId":"op-r","component":"remote","phase":"applied","targetVersion":"0.4.0","reason":null,"hostId":"h1","createdAt":1,"updatedAt":1},
                {"operationId":"op-d","component":"desktop","phase":"applied","targetVersion":"0.4.0","reason":null,"hostId":null,"createdAt":2,"updatedAt":2}
            ]}"#,
        )
        .unwrap();
        let ids: Vec<_> = Journal::load(dir.path())
            .entries
            .into_iter()
            .map(|entry| entry.operation_id)
            .collect();
        assert_eq!(ids, ["op-d"]);
    }

    #[test]
    fn a_core_entry_from_an_earlier_version_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let path = Journal::path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            &path,
            r#"{"entries":[
                {"operationId":"op-c","component":"core","phase":"applied","targetVersion":"0.4.0","reason":null,"hostId":null,"createdAt":1,"updatedAt":1},
                {"operationId":"op-d","component":"desktop","phase":"applied","targetVersion":"0.4.0","reason":null,"hostId":null,"createdAt":2,"updatedAt":2}
            ]}"#,
        )
        .unwrap();
        let journal = Journal::load(dir.path());
        assert_eq!(journal.entries.len(), 1);
        assert_eq!(journal.entries[0].operation_id, "op-d");
    }
}
