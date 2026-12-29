//! Messages ChatGPT's server does not have yet, sealed on this computer.
//!
//! They have their own file rather than a table in `history.sqlite3`: the
//! size limit there counts every page of the file but deletes only Codex
//! history, so stored chats would push that history out.

use crate::crypto::JournalCipher;
use crate::error::AppResult;
use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::{Path, PathBuf};
use vellum_proxy_runtime::desktop_chat::types::{ChatTurnStore, LocalMessage};

pub const FILE_NAME: &str = "chat-fallback.sqlite3";
/// Where a file goes whose key is gone. Only the last one is kept.
const UNREADABLE_FILE_NAME: &str = "chat-fallback.unreadable.sqlite3";

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// Nobody opened or continued the chat for this long: its messages go.
const ABANDONED_AFTER_MS: i64 = 180 * DAY_MS;
/// The size limit never takes a chat that was opened or continued since.
const RECENT_MS: i64 = 30 * DAY_MS;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Cleanup runs with the first use after a start and then once in this many,
/// so that saving an answer as it streams does not pay for it each time.
const USES_PER_CLEANUP: u64 = 64;

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS chat_store (
        name  TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS chat_conversation (
        conversation_key TEXT PRIMARY KEY,
        touched_at       INTEGER NOT NULL
    );
    CREATE TABLE IF NOT EXISTS chat_message (
        message_key      TEXT PRIMARY KEY,
        conversation_key TEXT NOT NULL,
        sequence         INTEGER NOT NULL,
        sealed           BLOB NOT NULL
    );
    CREATE INDEX IF NOT EXISTS ix_chat_message_conversation
        ON chat_message(conversation_key, sequence);";

type Stored<T> = Result<T, String>;

/// Opens its file with the first message to keep, so an installation that
/// never uses the fallback never gets one.
pub struct ChatFallbackStore {
    root: PathBuf,
    load_cipher: fn(&Path) -> AppResult<JournalCipher>,
    open: Mutex<Option<Database>>,
}

impl ChatFallbackStore {
    pub fn new(root: PathBuf) -> Self {
        Self::with_cipher(root, JournalCipher::load_or_create)
    }

    fn with_cipher(root: PathBuf, load_cipher: fn(&Path) -> AppResult<JournalCipher>) -> Self {
        Self {
            root,
            load_cipher,
            open: Mutex::new(None),
        }
    }

    /// Runs `work` on the database, creating it first. After a failure the
    /// next call opens the file again, so a passing problem does not last.
    fn write<T>(&self, work: impl FnOnce(&mut Database) -> Stored<T>) -> Stored<T> {
        let mut open = self.open.lock();
        let mut database = match open.take() {
            Some(database) => database,
            None => self.open()?,
        };
        let result = work(&mut database)?;
        database.clean_up_when_due();
        *open = Some(database);
        Ok(result)
    }

    /// Messages sealed with a key that is gone can never be read again, but
    /// without this they would keep every later one from being stored.
    fn open(&self) -> Stored<Database> {
        // The key may only be out of reach for now, so this failure must not
        // touch the file.
        let cipher = (self.load_cipher)(&self.root).map_err(|error| error.to_string())?;
        let path = self.root.join(FILE_NAME);
        let database = Database::open(&path, cipher)?;
        if database.has_its_first_key()? {
            return Ok(database);
        }
        let cipher = database.close()?;
        set_aside(&path, &self.root.join(UNREADABLE_FILE_NAME))
            .map_err(|error| format!("chat fallback storage: {error}"))?;
        log::warn!(
            "[ChatFallback] the kept chat messages were sealed with another key; \
             moved them to {UNREADABLE_FILE_NAME} and started over"
        );
        Database::open(&path, cipher)
    }

    /// Like [`Self::write`], but `None` when nothing was ever kept.
    fn read<T>(&self, work: impl FnOnce(&mut Database) -> Stored<T>) -> Stored<Option<T>> {
        let kept = self.root.join(FILE_NAME).try_exists();
        if !kept.map_err(|error| format!("chat fallback storage: {error}"))? {
            return Ok(None);
        }
        self.write(work).map(Some)
    }
}

impl ChatTurnStore for ChatFallbackStore {
    fn load(&self, owner: &str, conversation_id: &str) -> Stored<Vec<LocalMessage>> {
        let messages = self.read(|database| database.load(owner, conversation_id))?;
        Ok(messages.unwrap_or_default())
    }

    fn save(&self, owner: &str, message: &LocalMessage) -> Stored<()> {
        self.write(|database| database.save(owner, message))
    }

    fn remove(&self, owner: &str, conversation_id: &str, ids: &[String]) -> Stored<()> {
        self.read(|database| database.remove(owner, conversation_id, ids))
            .map(drop)
    }

    fn forget_conversation(&self, owner: &str, conversation_id: &str) -> Stored<()> {
        self.read(|database| database.forget(owner, conversation_id))
            .map(drop)
    }
}

struct Database {
    connection: Connection,
    cipher: JournalCipher,
    uses: u64,
}

impl Database {
    fn open(path: &Path, cipher: JournalCipher) -> Stored<Self> {
        let connection = Connection::open(path).map_err(storage)?;
        // First, because SQLite takes it only while the file is empty. It lets
        // the file shrink again after a cleanup.
        connection
            .pragma_update(None, "auto_vacuum", "INCREMENTAL")
            .map_err(storage)?;
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(storage)?;
        connection
            .pragma_update(None, "synchronous", "NORMAL")
            .map_err(storage)?;
        connection.execute_batch(SCHEMA).map_err(storage)?;
        let database = Self {
            connection,
            cipher,
            uses: 0,
        };
        database
            .connection
            .execute(
                "INSERT OR IGNORE INTO chat_store (name, value) VALUES ('key', ?1)",
                [database.key_check()?],
            )
            .map_err(storage)?;
        Ok(database)
    }

    fn close(self) -> Stored<JournalCipher> {
        self.connection
            .close()
            .map_err(|(_, error)| storage(error))?;
        Ok(self.cipher)
    }

    fn key_check(&self) -> Stored<String> {
        self.fingerprint(&["key check"])
    }

    /// Rows are found by keyed fingerprints. Under another key nothing would
    /// match, and kept messages would look like none.
    fn has_its_first_key(&self) -> Stored<bool> {
        let first: String = self
            .connection
            .query_row(
                "SELECT value FROM chat_store WHERE name = 'key'",
                [],
                |row| row.get(0),
            )
            .map_err(storage)?;
        Ok(first == self.key_check()?)
    }

    fn load(&mut self, owner: &str, conversation_id: &str) -> Stored<Vec<LocalMessage>> {
        let conversation = self.conversation_key(owner, conversation_id)?;
        let rows = self.sealed_rows(&conversation).map_err(storage)?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let found = rows.len();
        let messages: Vec<_> = rows
            .into_iter()
            .filter_map(|(key, sequence, sealed)| {
                let mut message = self.unseal(owner, conversation_id, &key, &sealed).ok()?;
                message.sequence = sequence;
                Some(message)
            })
            .collect();
        if messages.len() < found {
            log::warn!(
                "[ChatFallback] left out {} of {found} kept messages of a chat: damaged",
                found - messages.len()
            );
        }
        // Reading must still work when the disk is full.
        if let Err(error) = touch(&self.connection, &conversation, now_ms()) {
            log::warn!("[ChatFallback] could not note that a chat was opened: {error}");
        }
        Ok(messages)
    }

    fn sealed_rows(&self, conversation: &str) -> rusqlite::Result<Vec<(String, u64, Vec<u8>)>> {
        self.connection
            .prepare_cached(
                "SELECT message_key, sequence, sealed FROM chat_message
                 WHERE conversation_key = ?1 ORDER BY sequence",
            )?
            .query_map([conversation], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect()
    }

    fn save(&mut self, owner: &str, message: &LocalMessage) -> Stored<()> {
        let conversation = self.conversation_key(owner, &message.conversation_id)?;
        let key = self.message_key(owner, &message.conversation_id, &message.id)?;
        let sealed = self.seal(owner, message, &key)?;
        self.in_transaction(|connection| {
            connection
                .prepare_cached(
                    "INSERT INTO chat_message (message_key, conversation_key, sequence, sealed)
                     VALUES (?1, ?2,
                         (SELECT COALESCE(MAX(sequence), 0) + 1 FROM chat_message
                          WHERE conversation_key = ?2),
                         ?3)
                     ON CONFLICT(message_key) DO UPDATE SET sealed = excluded.sealed",
                )?
                .execute(params![key, conversation, sealed])?;
            touch(connection, &conversation, now_ms())
        })
    }

    fn remove(&mut self, owner: &str, conversation_id: &str, ids: &[String]) -> Stored<()> {
        let conversation = self.conversation_key(owner, conversation_id)?;
        let keys = ids
            .iter()
            .map(|id| self.message_key(owner, conversation_id, id))
            .collect::<Stored<Vec<_>>>()?;
        self.in_transaction(|connection| {
            for key in &keys {
                connection.execute("DELETE FROM chat_message WHERE message_key = ?1", [key])?;
            }
            connection.execute(
                "DELETE FROM chat_conversation WHERE conversation_key = ?1 AND NOT EXISTS
                     (SELECT 1 FROM chat_message WHERE conversation_key = ?1)",
                [&conversation],
            )?;
            Ok(())
        })
    }

    fn forget(&mut self, owner: &str, conversation_id: &str) -> Stored<()> {
        let conversation = self.conversation_key(owner, conversation_id)?;
        self.in_transaction(|connection| drop_conversation(connection, &conversation))
    }

    fn clean_up_when_due(&mut self) {
        let due = self.uses.is_multiple_of(USES_PER_CLEANUP);
        self.uses += 1;
        if !due {
            return;
        }
        match self.clean_up(now_ms(), MAX_FILE_BYTES) {
            Ok(0) => {}
            Ok(dropped) => log::info!("[ChatFallback] dropped {dropped} chats untouched for long"),
            Err(error) => log::warn!("[ChatFallback] cleanup failed: {error}"),
        }
    }

    /// Returns how many conversations it dropped.
    fn clean_up(&mut self, now: i64, max_bytes: u64) -> Stored<usize> {
        let mut dropped = 0;
        while let Some(conversation) = self.next_to_drop(now, max_bytes).map_err(storage)? {
            self.in_transaction(|connection| drop_conversation(connection, &conversation))?;
            dropped += 1;
        }
        self.release_free_pages().map_err(storage)?;
        Ok(dropped)
    }

    /// The conversation untouched for longest, if its time is up or the file
    /// is too large.
    fn next_to_drop(&self, now: i64, max_bytes: u64) -> rusqlite::Result<Option<String>> {
        let kept_for = if self.used_bytes()? > max_bytes {
            RECENT_MS
        } else {
            ABANDONED_AFTER_MS
        };
        self.connection
            .query_row(
                "SELECT conversation_key FROM chat_conversation
                 WHERE touched_at < ?1 ORDER BY touched_at LIMIT 1",
                [now - kept_for],
                |row| row.get(0),
            )
            .optional()
    }

    fn used_bytes(&self) -> rusqlite::Result<u64> {
        let pragma = |name| {
            self.connection
                .pragma_query_value(None, name, |row| row.get::<_, u64>(0))
        };
        Ok((pragma("page_count")? - pragma("freelist_count")?) * pragma("page_size")?)
    }

    fn release_free_pages(&self) -> rusqlite::Result<()> {
        // Each step gives back a single page.
        let mut statement = self.connection.prepare("PRAGMA incremental_vacuum")?;
        let mut pages = statement.query([])?;
        while pages.next()?.is_some() {}
        Ok(())
    }

    fn in_transaction(
        &mut self,
        work: impl FnOnce(&Connection) -> rusqlite::Result<()>,
    ) -> Stored<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage)?;
        work(&transaction).map_err(storage)?;
        transaction.commit().map_err(storage)
    }

    fn seal(&self, owner: &str, message: &LocalMessage, key: &str) -> Stored<Vec<u8>> {
        let plain = serde_json::to_vec(message).map_err(|error| error.to_string())?;
        let packed = zstd::encode_all(plain.as_slice(), 3).map_err(|error| error.to_string())?;
        self.cipher
            .seal(&packed, &bound_to(owner, &message.conversation_id, key))
            .map_err(|error| error.to_string())
    }

    fn unseal(
        &self,
        owner: &str,
        conversation_id: &str,
        key: &str,
        sealed: &[u8],
    ) -> Stored<LocalMessage> {
        let packed = self
            .cipher
            .open(sealed, &bound_to(owner, conversation_id, key))
            .map_err(|error| error.to_string())?;
        let plain = zstd::decode_all(packed.as_slice()).map_err(|error| error.to_string())?;
        serde_json::from_slice(&plain).map_err(|error| error.to_string())
    }

    fn conversation_key(&self, owner: &str, conversation_id: &str) -> Stored<String> {
        self.fingerprint(&["conversation", owner, conversation_id])
    }

    fn message_key(&self, owner: &str, conversation_id: &str, id: &str) -> Stored<String> {
        self.fingerprint(&["message", owner, conversation_id, id])
    }

    fn fingerprint(&self, parts: &[&str]) -> Stored<String> {
        self.cipher
            .fingerprint(&joined(parts))
            .map_err(|error| error.to_string())
    }
}

/// What a sealed message is tied to, so that a row moved to another account,
/// chat or message does not open. The row's key stands for the message id,
/// which is known only after opening.
fn bound_to(owner: &str, conversation_id: &str, message_key: &str) -> Vec<u8> {
    joined(&["chat message", owner, conversation_id, message_key])
}

/// JSON keeps the parts apart: `["a","bc"]` is not `["ab","c"]`.
fn joined(parts: &[&str]) -> Vec<u8> {
    serde_json::json!(parts).to_string().into_bytes()
}

fn touch(connection: &Connection, conversation: &str, now: i64) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "INSERT INTO chat_conversation (conversation_key, touched_at) VALUES (?1, ?2)
             ON CONFLICT(conversation_key) DO UPDATE SET touched_at = excluded.touched_at",
        )?
        .execute(params![conversation, now])
        .map(drop)
}

fn drop_conversation(connection: &Connection, conversation: &str) -> rusqlite::Result<()> {
    for table in ["chat_message", "chat_conversation"] {
        connection.execute(
            &format!("DELETE FROM {table} WHERE conversation_key = ?1"),
            [conversation],
        )?;
    }
    Ok(())
}

fn storage(error: rusqlite::Error) -> String {
    format!("chat fallback storage: {error}")
}

/// Moves a closed database. SQLite removes the two extra files on closing
/// unless another program still has it open; then they belong with it.
fn set_aside(path: &Path, aside: &Path) -> std::io::Result<()> {
    for suffix in ["-wal", "-shm", ""] {
        let with_suffix = |path: &Path| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            PathBuf::from(name)
        };
        match std::fs::rename(with_suffix(path), with_suffix(aside)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use serde_json::{json, Value};
    use tempfile::TempDir;
    use vellum_proxy_runtime::desktop_chat::types::{LocalMessageState, Standing};

    const OWNER: &str = "owner-a";
    const CHAT: &str = "conversation-a";

    fn key(byte: u8) -> AppResult<JournalCipher> {
        JournalCipher::from_key(vec![byte; crate::crypto::KEY_BYTES], "test")
    }

    fn store(dir: &TempDir) -> ChatFallbackStore {
        ChatFallbackStore::with_cipher(dir.path().into(), |_| key(0x42))
    }

    fn message(conversation_id: &str, id: &str, text: &str) -> LocalMessage {
        LocalMessage {
            id: id.into(),
            parent_id: format!("parent-of-{id}"),
            conversation_id: conversation_id.into(),
            sequence: 0,
            message: json!({
                "id": id,
                "author": {"role": "user"},
                "create_time": 1_766_990_000.25,
                "content": {"content_type": "text", "parts": [text]},
                "metadata": {"attachments": [{"id": "file-1", "name": "plan.png", "size": 12}]}
            }),
            state: LocalMessageState::Complete,
            write_attempts: 0,
            sent: false,
            standing: Standing::Current,
            beside: Vec::new(),
        }
    }

    fn save(store: &ChatFallbackStore, conversation_id: &str, ids: &[&str]) {
        for id in ids {
            store
                .save(OWNER, &message(conversation_id, id, "text"))
                .unwrap();
        }
    }

    fn ids(store: &ChatFallbackStore, conversation_id: &str) -> Vec<String> {
        store
            .load(OWNER, conversation_id)
            .unwrap()
            .into_iter()
            .map(|message| message.id)
            .collect()
    }

    /// Looks into the open database, past the store's own functions.
    fn inside<T>(store: &ChatFallbackStore, look: impl FnOnce(&mut Database) -> T) -> T {
        look(store.open.lock().as_mut().expect("the store is open"))
    }

    fn untouched_for(store: &ChatFallbackStore, conversation_id: &str, days: i64) {
        inside(store, |database| {
            let conversation = database.conversation_key(OWNER, conversation_id).unwrap();
            touch(
                &database.connection,
                &conversation,
                now_ms() - days * DAY_MS,
            )
            .unwrap();
        });
    }

    fn count(store: &ChatFallbackStore, table: &str) -> u64 {
        inside(store, |database| {
            database
                .connection
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap()
        })
    }

    #[test]
    fn looking_for_messages_never_creates_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        assert!(store.load(OWNER, CHAT).unwrap().is_empty());
        store.remove(OWNER, CHAT, &["message-1".into()]).unwrap();
        store.forget_conversation(OWNER, CHAT).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        save(&store, CHAT, &["message-1"]);
        assert!(dir.path().join(FILE_NAME).exists());
    }

    #[test]
    fn messages_come_back_as_they_were_saved_and_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let question = message(CHAT, "question", "Which week is free?");
        let mut answer = message(CHAT, "answer", "The second one.");
        answer.state = LocalMessageState::Interrupted;
        answer.write_attempts = 2;
        // The store numbers messages itself, whatever the caller put there.
        answer.sequence = 77;
        {
            let store = store(&dir);
            store.save(OWNER, &question).unwrap();
            store.save(OWNER, &answer).unwrap();
        }
        let expected = vec![
            LocalMessage {
                sequence: 1,
                ..question
            },
            LocalMessage {
                sequence: 2,
                ..answer
            },
        ];
        assert_eq!(store(&dir).load(OWNER, CHAT).unwrap(), expected);
    }

    #[test]
    fn a_replaced_message_keeps_its_place() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["question", "answer", "next-question"]);
        let mut finished = message(CHAT, "answer", "The whole answer.");
        finished.write_attempts = 1;
        store.save(OWNER, &finished).unwrap();
        let kept = store.load(OWNER, CHAT).unwrap();
        assert_eq!(kept.len(), 3);
        assert_eq!(
            kept[1],
            LocalMessage {
                sequence: 2,
                ..finished
            }
        );
    }

    #[test]
    fn a_new_message_comes_after_every_kept_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["one", "two", "three"]);
        store
            .remove(OWNER, CHAT, &["two".into(), "three".into()])
            .unwrap();
        save(&store, CHAT, &["four"]);
        assert_eq!(ids(&store, CHAT), ["one", "four"]);
    }

    #[test]
    fn accounts_and_chats_do_not_see_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["message-1"]);
        assert!(store.load("owner-b", CHAT).unwrap().is_empty());
        assert!(store.load(OWNER, "conversation-b").unwrap().is_empty());
        // The same id elsewhere is another message, not a replacement.
        store
            .save("owner-b", &message(CHAT, "message-1", "other"))
            .unwrap();
        save(&store, "conversation-b", &["message-1"]);
        store
            .remove("owner-b", CHAT, &["message-1".into()])
            .unwrap();
        store.forget_conversation(OWNER, "conversation-b").unwrap();
        assert_eq!(ids(&store, CHAT), ["message-1"]);
        assert_eq!(count(&store, "chat_message"), 1);
        assert_eq!(count(&store, "chat_conversation"), 1);
    }

    #[test]
    fn removing_takes_only_the_named_messages() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["one", "two", "three"]);
        store
            .remove(OWNER, CHAT, &["two".into(), "never-kept".into()])
            .unwrap();
        assert_eq!(ids(&store, CHAT), ["one", "three"]);
        store
            .remove(OWNER, CHAT, &["one".into(), "three".into()])
            .unwrap();
        assert!(ids(&store, CHAT).is_empty());
        assert_eq!(count(&store, "chat_conversation"), 0);
    }

    #[test]
    fn a_forgotten_chat_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["one", "two"]);
        save(&store, "conversation-b", &["three"]);
        store.forget_conversation(OWNER, CHAT).unwrap();
        assert!(ids(&store, CHAT).is_empty());
        assert_eq!(ids(&store, "conversation-b"), ["three"]);
        assert_eq!(count(&store, "chat_message"), 1);
        assert_eq!(count(&store, "chat_conversation"), 1);
    }

    #[test]
    fn neither_ids_nor_text_can_be_read_from_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        store
            .save(OWNER, &message(CHAT, "message-1", "a private sentence"))
            .unwrap();
        let mut bytes = Vec::new();
        for entry in std::fs::read_dir(dir.path()).unwrap() {
            // Windows locks a part of the shared-memory file.
            if let Ok(content) = std::fs::read(entry.unwrap().path()) {
                bytes.extend(content);
            }
        }
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("chat_message"), "the database was read");
        for secret in [OWNER, CHAT, "message-1", "private", "plan.png", "file-1"] {
            assert!(!content.contains(secret), "{secret} is readable");
        }
    }

    #[test]
    fn a_damaged_message_is_left_out_and_the_others_stay() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["one", "two", "three"]);
        inside(&store, |database| {
            let changed = database
                .connection
                .execute(
                    "UPDATE chat_message SET sealed = zeroblob(length(sealed)) WHERE sequence = 2",
                    [],
                )
                .unwrap();
            assert_eq!(changed, 1);
        });
        assert_eq!(ids(&store, CHAT), ["one", "three"]);
        save(&store, CHAT, &["two"]);
        assert_eq!(ids(&store, CHAT), ["one", "two", "three"]);
    }

    #[test]
    fn a_message_moved_to_another_chat_does_not_open_there() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["one"]);
        inside(&store, |database| {
            let other = database.conversation_key(OWNER, "conversation-b").unwrap();
            database
                .connection
                .execute("UPDATE chat_message SET conversation_key = ?1", [other])
                .unwrap();
        });
        assert!(ids(&store, "conversation-b").is_empty());
    }

    #[test]
    fn a_lost_key_does_not_keep_later_messages_from_being_stored() {
        let dir = tempfile::tempdir().unwrap();
        save(&store(&dir), CHAT, &["message-1"]);
        let rekeyed = ChatFallbackStore::with_cipher(dir.path().into(), |_| key(0x43));
        assert!(ids(&rekeyed, CHAT).is_empty());
        save(&rekeyed, CHAT, &["message-2"]);
        assert_eq!(ids(&rekeyed, CHAT), ["message-2"]);
        drop(rekeyed);
        let reopened = ChatFallbackStore::with_cipher(dir.path().into(), |_| key(0x43));
        assert_eq!(ids(&reopened, CHAT), ["message-2"]);
    }

    #[test]
    fn messages_whose_key_was_lost_are_set_aside_and_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        save(&store(&dir), CHAT, &["message-1"]);
        let rekeyed = ChatFallbackStore::with_cipher(dir.path().into(), |_| key(0x43));
        save(&rekeyed, CHAT, &["message-2"]);
        drop(rekeyed);

        // Somebody who gets the old key back can put the file back too.
        let restored = tempfile::tempdir().unwrap();
        std::fs::copy(
            dir.path().join(UNREADABLE_FILE_NAME),
            restored.path().join(FILE_NAME),
        )
        .unwrap();
        assert_eq!(ids(&store(&restored), CHAT), ["message-1"]);

        // A second loss replaces the file of the first.
        let again = ChatFallbackStore::with_cipher(dir.path().into(), |_| key(0x44));
        save(&again, CHAT, &["message-3"]);
        assert_eq!(ids(&again, CHAT), ["message-3"]);
    }

    #[test]
    fn a_key_that_cannot_be_read_right_now_is_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        save(&store(&dir), CHAT, &["message-1"]);
        let lock = dir.path().join("locked");
        std::fs::write(&lock, b"").unwrap();
        let store = ChatFallbackStore::with_cipher(dir.path().into(), |root| {
            if root.join("locked").exists() {
                return Err(AppError::Message("the key is locked".into()));
            }
            key(0x42)
        });
        assert_eq!(store.load(OWNER, CHAT).unwrap_err(), "the key is locked");
        assert!(!dir.path().join(UNREADABLE_FILE_NAME).exists());
        std::fs::remove_file(lock).unwrap();
        assert_eq!(ids(&store, CHAT), ["message-1"]);
    }

    #[test]
    fn a_file_that_is_no_database_is_an_error_and_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let garbage = "not a database ".repeat(100);
        std::fs::write(&path, &garbage).unwrap();
        let store = store(&dir);
        assert!(store.load(OWNER, CHAT).is_err());
        assert!(store
            .save(OWNER, &message(CHAT, "message-1", "text"))
            .is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), garbage);
    }

    #[test]
    fn after_a_failure_the_file_is_opened_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["message-1"]);
        inside(&store, |database| {
            database
                .connection
                .execute_batch("PRAGMA query_only = ON")
                .unwrap();
        });
        let next = message(CHAT, "message-2", "text");
        assert!(store.save(OWNER, &next).is_err());
        store.save(OWNER, &next).unwrap();
        assert_eq!(ids(&store, CHAT), ["message-1", "message-2"]);
    }

    #[test]
    fn a_full_disk_does_not_stop_reading() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["message-1"]);
        inside(&store, |database| {
            database
                .connection
                .execute_batch("PRAGMA query_only = ON")
                .unwrap();
        });
        assert_eq!(ids(&store, CHAT), ["message-1"]);
    }

    #[test]
    fn saving_a_growing_answer_does_not_grow_the_file_with_every_save() {
        const SAVES: usize = 400;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        save(&store, CHAT, &["question"]);
        let mut answer = message(CHAT, "answer", "");
        answer.state = LocalMessageState::Streaming;
        let mut text = String::new();
        let started = std::time::Instant::now();
        for save in 0..SAVES {
            text += &noise(save, 512);
            answer.message["content"]["parts"][0] = Value::from(text.as_str());
            store.save(OWNER, &answer).unwrap();
        }
        println!(
            "{SAVES} saves up to {} KiB took {:?} each",
            text.len() / 1024,
            started.elapsed() / SAVES as u32
        );
        let used = inside(&store, |database| {
            let pages: u64 = database
                .connection
                .pragma_query_value(None, "page_count", |row| row.get(0))
                .unwrap();
            pages * 4096
        });
        assert!(used < 4 * text.len() as u64, "{used} bytes");
        let log = std::fs::metadata(dir.path().join(format!("{FILE_NAME}-wal"))).unwrap();
        assert!(log.len() < 16 * 1024 * 1024, "{} bytes", log.len());
        assert_eq!(
            store.load(OWNER, CHAT).unwrap()[1].message["content"]["parts"][0],
            text
        );
    }

    /// Text that hardly compresses: at best to half its size, being hex.
    fn noise(seed: usize, len: usize) -> String {
        use sha2::{Digest, Sha256};
        (0..len.div_ceil(64))
            .map(|part| hex::encode(Sha256::digest(format!("{seed}/{part}"))))
            .collect()
    }

    #[test]
    fn chats_untouched_for_180_days_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        for chat in ["old", "opened", "younger"] {
            save(&store, chat, &["message-1"]);
        }
        untouched_for(&store, "old", 181);
        untouched_for(&store, "opened", 181);
        untouched_for(&store, "younger", 179);
        // Opening a chat counts as touching it.
        ids(&store, "opened");
        let dropped = inside(&store, |database| {
            database.clean_up(now_ms(), MAX_FILE_BYTES).unwrap()
        });
        assert_eq!(dropped, 1);
        assert!(ids(&store, "old").is_empty());
        assert_eq!(ids(&store, "opened"), ["message-1"]);
        assert_eq!(ids(&store, "younger"), ["message-1"]);
    }

    #[test]
    fn a_file_over_its_limit_loses_the_oldest_chats_but_no_recent_one() {
        const LIMIT: u64 = 256 * 1024;
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        let chats = [("a", 90), ("b", 60), ("c", 45), ("d", 29), ("e", 1)];
        for (seed, (chat, days)) in chats.into_iter().enumerate() {
            // About 100 KiB each once packed.
            let text = noise(seed, 200 * 1024);
            store
                .save(OWNER, &message(chat, "message-1", &text))
                .unwrap();
            untouched_for(&store, chat, days);
        }
        let pages = |store: &ChatFallbackStore| {
            inside(store, |database| {
                database
                    .connection
                    .pragma_query_value(None, "page_count", |row| row.get::<_, u64>(0))
                    .unwrap()
            })
        };
        let before = pages(&store);
        let clean = |max| inside(&store, |database| database.clean_up(now_ms(), max).unwrap());
        assert_eq!(clean(MAX_FILE_BYTES), 0);
        assert_eq!(clean(LIMIT), 3);
        assert!(
            pages(&store) * 4096 <= LIMIT && pages(&store) < before,
            "the file gives the space back"
        );
        // Still over an even smaller limit, but these two are recent.
        assert_eq!(clean(1), 0);
        for (chat, days) in chats {
            assert_eq!(ids(&store, chat).len(), usize::from(days < 30), "{chat}");
        }
    }

    #[test]
    fn cleanup_runs_after_a_start_and_then_once_in_a_while() {
        let dir = tempfile::tempdir().unwrap();
        {
            let store = store(&dir);
            for chat in ["old", "older"] {
                save(&store, chat, &["message-1"]);
                untouched_for(&store, chat, 200);
            }
            save(&store, CHAT, &["message-1"]);
            assert_eq!(count(&store, "chat_conversation"), 3);
        }
        let store = store(&dir);
        // The chat that is opened first is touched before the cleanup looks.
        assert_eq!(ids(&store, "old"), ["message-1"]);
        assert_eq!(count(&store, "chat_conversation"), 2);
        untouched_for(&store, "old", 200);
        for _ in 1..USES_PER_CLEANUP {
            ids(&store, CHAT);
        }
        assert_eq!(count(&store, "chat_conversation"), 2);
        ids(&store, CHAT);
        assert_eq!(count(&store, "chat_conversation"), 1);
    }

    #[test]
    fn answers_streaming_at_once_do_not_disturb_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let store = store(&dir);
        std::thread::scope(|scope| {
            for writer in 0..4 {
                let store = &store;
                scope.spawn(move || {
                    for turn in 0..10 {
                        let id = format!("message-{writer}-{turn}");
                        store.save(OWNER, &message(CHAT, &id, "text")).unwrap();
                    }
                });
            }
        });
        let sequences: Vec<_> = store
            .load(OWNER, CHAT)
            .unwrap()
            .into_iter()
            .map(|message| message.sequence)
            .collect();
        assert_eq!(sequences, (1..=40).collect::<Vec<u64>>());
    }
}
