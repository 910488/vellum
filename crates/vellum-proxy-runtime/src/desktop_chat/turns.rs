//! Keeps track of the conversations whose latest answer comes from the pool,
//! so Desktop's questions about a running answer are not sent to a server
//! that knows nothing of it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;

/// Desktop waits for the answer to its stop request before it lets go of the
/// stream, so this only bounds a stuck store.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// One conversation of one signed-in account.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ChatKey {
    pub owner: String,
    pub conversation_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnState {
    Running,
    Finished,
}

#[derive(Default)]
pub struct Turns {
    turns: Mutex<HashMap<ChatKey, Turn>>,
}

struct Turn {
    stop: watch::Sender<bool>,
    /// Closes when the turn's guard is dropped.
    running: watch::Receiver<()>,
}

/// Held for as long as an answer is prepared or streamed.
pub struct RunningTurn {
    stop: watch::Receiver<bool>,
    _running: watch::Sender<()>,
}

impl RunningTurn {
    /// Resolves once the user stops the answer, or a newer turn replaces it.
    pub async fn stopped(&mut self) {
        let _ = self.stop.wait_for(|stop| *stop).await;
    }
}

impl Turns {
    /// Starts a turn, ending one that still runs in the same conversation.
    pub async fn begin(&self, key: &ChatKey) -> RunningTurn {
        self.stop(key).await;
        let (stop, stop_seen) = watch::channel(false);
        let (running, running_seen) = watch::channel(());
        self.lock().insert(
            key.clone(),
            Turn {
                stop,
                running: running_seen,
            },
        );
        RunningTurn {
            stop: stop_seen,
            _running: running,
        }
    }

    /// `None` when the conversation's latest answer is not from here.
    pub fn state(&self, key: &ChatKey) -> Option<TurnState> {
        self.lock()
            .get(key)
            .map(|turn| match turn.running.has_changed() {
                Ok(_) => TurnState::Running,
                Err(_) => TurnState::Finished,
            })
    }

    /// Ends the conversation's turn and waits until what it had is stored.
    /// Returns whether the conversation's latest answer is from here.
    pub async fn stop(&self, key: &ChatKey) -> bool {
        let mut running = {
            let turns = self.lock();
            let Some(turn) = turns.get(key) else {
                return false;
            };
            let _ = turn.stop.send(true);
            turn.running.clone()
        };
        let _ = tokio::time::timeout(STOP_WAIT, async {
            while running.changed().await.is_ok() {}
        })
        .await;
        true
    }

    /// ChatGPT itself answers this conversation again.
    pub fn forget(&self, key: &ChatKey) {
        self.lock().remove(key);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<ChatKey, Turn>> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use super::*;

    fn key() -> ChatKey {
        ChatKey {
            owner: "owner".into(),
            conversation_id: "chat".into(),
        }
    }

    #[tokio::test]
    async fn a_turn_runs_until_its_guard_is_gone() {
        let turns = Turns::default();
        assert_eq!(turns.state(&key()), None);
        let turn = turns.begin(&key()).await;
        assert_eq!(turns.state(&key()), Some(TurnState::Running));
        drop(turn);
        assert_eq!(turns.state(&key()), Some(TurnState::Finished));
        assert!(turns.stop(&key()).await);
        turns.forget(&key());
        assert!(!turns.stop(&key()).await);
    }

    #[tokio::test]
    async fn stopping_waits_until_the_turn_has_stored_its_text() {
        let turns = Turns::default();
        let mut turn = turns.begin(&key()).await;
        let stored = Arc::new(AtomicBool::new(false));
        let task = tokio::spawn({
            let stored = stored.clone();
            async move {
                turn.stopped().await;
                tokio::time::sleep(Duration::from_millis(30)).await;
                stored.store(true, Ordering::SeqCst);
            }
        });
        assert!(turns.stop(&key()).await);
        assert!(stored.load(Ordering::SeqCst));
        task.await.unwrap();
    }

    #[tokio::test]
    async fn a_new_turn_ends_the_one_before() {
        let turns = Arc::new(Turns::default());
        let mut first = turns.begin(&key()).await;
        let task = tokio::spawn(async move { first.stopped().await });
        let _second = turns.begin(&key()).await;
        assert!(task.is_finished() || task.await.is_ok());
        assert_eq!(turns.state(&key()), Some(TurnState::Running));
    }
}
