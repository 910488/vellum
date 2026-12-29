//! Keeps track of the sends on their way through the relay, so Desktop's
//! questions about an answer from the pool are not sent to a server that knows
//! nothing of it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

/// Desktop waits for the answer to its stop request before it lets go of the
/// stream, so this only bounds a stuck store.
const STOP_WAIT: Duration = Duration::from_secs(5);

/// Desktop may still ask about an answer, or stop it, while the last words are
/// on their way. After that the chat can have moved on elsewhere.
const JUST_FINISHED: Duration = Duration::from_secs(10);

/// One conversation of one signed-in account.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ChatKey {
    pub owner: String,
    pub conversation_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnState {
    Running,
    JustFinished,
}

#[derive(Default)]
pub struct Turns {
    turns: Mutex<HashMap<ChatKey, Turn>>,
}

struct Turn {
    stop: watch::Sender<bool>,
    /// When the turn's guard was dropped.
    ended: watch::Receiver<Option<Instant>>,
    is_with_chatgpt: Arc<AtomicBool>,
}

impl Turn {
    /// `None` when ChatGPT is the one to ask.
    fn state(&self) -> Option<TurnState> {
        if self.is_with_chatgpt.load(Ordering::SeqCst) {
            return None;
        }
        match *self.ended.borrow() {
            None => Some(TurnState::Running),
            Some(at) if at.elapsed() < JUST_FINISHED => Some(TurnState::JustFinished),
            Some(_) => None,
        }
    }
}

/// Held for as long as an answer is prepared or streamed.
pub struct RunningTurn {
    stop: watch::Receiver<bool>,
    ended: watch::Sender<Option<Instant>>,
    is_with_chatgpt: Arc<AtomicBool>,
}

impl RunningTurn {
    /// Resolves once the user stops the answer, or a newer turn replaces it.
    pub async fn stopped(&mut self) {
        let _ = self.stop.wait_for(|stop| *stop).await;
    }

    /// Leaves the turn to ChatGPT: a stop goes there from now on. Returns
    /// whether the turn still runs.
    pub fn hand_over(&self) -> bool {
        self.is_with_chatgpt.store(true, Ordering::SeqCst);
        !*self.stop.borrow()
    }

    /// ChatGPT does not answer after all. Returns whether the turn still runs.
    pub fn take_back(&self) -> bool {
        self.is_with_chatgpt.store(false, Ordering::SeqCst);
        !*self.stop.borrow()
    }
}

impl Drop for RunningTurn {
    fn drop(&mut self) {
        self.ended.send_replace(Some(Instant::now()));
    }
}

impl Turns {
    /// Starts a turn, ending one that still runs in the same conversation.
    pub async fn begin(&self, key: &ChatKey) -> RunningTurn {
        self.stop(key).await;
        let (stop, stop_seen) = watch::channel(false);
        let (ended, ended_seen) = watch::channel(None);
        let is_with_chatgpt = Arc::new(AtomicBool::new(false));
        self.lock().insert(
            key.clone(),
            Turn {
                stop,
                ended: ended_seen,
                is_with_chatgpt: is_with_chatgpt.clone(),
            },
        );
        RunningTurn {
            stop: stop_seen,
            ended,
            is_with_chatgpt,
        }
    }

    /// `None` when the conversation's latest answer is not from here.
    pub fn state(&self, key: &ChatKey) -> Option<TurnState> {
        self.lock().get(key)?.state()
    }

    /// Whether a send of this conversation was seen here.
    pub fn knows(&self, key: &ChatKey) -> bool {
        self.lock().contains_key(key)
    }

    /// Ends the conversation's turn and waits until what it had is stored.
    /// Returns false when ChatGPT has to be told as well.
    pub async fn stop(&self, key: &ChatKey) -> bool {
        let mut ended = {
            let turns = self.lock();
            let Some(turn) = turns.get(key) else {
                return false;
            };
            turn.stop.send_replace(true);
            if turn.state().is_none() {
                return false;
            }
            turn.ended.clone()
        };
        let _ = tokio::time::timeout(STOP_WAIT, ended.wait_for(Option::is_some)).await;
        true
    }

    /// The conversation's next answer has nothing to do with this relay.
    pub fn forget(&self, key: &ChatKey) {
        self.lock().remove(key);
    }

    /// The same, unless an answer still runs here.
    pub fn forget_finished(&self, key: &ChatKey) {
        let mut turns = self.lock();
        if turns.get(key).and_then(Turn::state) != Some(TurnState::Running) {
            turns.remove(key);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<ChatKey, Turn>> {
        self.turns.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(turns.state(&key()), Some(TurnState::JustFinished));
        assert!(turns.stop(&key()).await);
        turns.forget(&key());
        assert!(!turns.stop(&key()).await);
    }

    #[tokio::test(start_paused = true)]
    async fn what_happens_later_is_chatgpts_business() {
        let turns = Turns::default();
        drop(turns.begin(&key()).await);
        tokio::time::sleep(JUST_FINISHED).await;
        assert_eq!(turns.state(&key()), None);
        assert!(!turns.stop(&key()).await);
    }

    #[tokio::test]
    async fn a_turn_handed_over_is_stopped_here_and_there() {
        let turns = Turns::default();
        let turn = turns.begin(&key()).await;
        assert!(turn.hand_over());
        assert_eq!(turns.state(&key()), None);
        assert!(!turns.stop(&key()).await, "ChatGPT has to hear of it");
        assert!(!turn.take_back(), "nobody waits for an answer any more");

        let turn = turns.begin(&key()).await;
        assert!(turn.hand_over() && turn.take_back());
        assert_eq!(turns.state(&key()), Some(TurnState::Running));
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
