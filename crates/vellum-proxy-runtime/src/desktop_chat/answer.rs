//! Runs one pool answer: passes it on to Desktop while keeping what has
//! arrived so far in the store.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use futures_util::stream::BoxStream;
use futures_util::{Stream, StreamExt};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};

use super::stream::{error_stream, AnswerEnd, AnswerHead, AnswerStream};
use super::turns::{ChatKey, RunningTurn};
use super::types::{ChatFallbackHost, ChatTurnStore, LocalMessage, LocalMessageState, Standing};

/// Desktop gives up on a stream that is silent for 60 seconds, and a model may
/// think for longer than that before its first word.
const KEEPALIVE_EVERY: Duration = Duration::from_secs(15);
const KEEPALIVE: &[u8] = b": keepalive\n\n";
const SAVE_EVERY: Duration = Duration::from_secs(1);
/// An upstream this long without a byte is taken for dead.
const SILENCE_LIMIT: Duration = Duration::from_secs(5 * 60);
/// How long a stopped stream stays open for Desktop to close it itself. Ending
/// it first would look like a broken connection.
const STOP_GRACE: Duration = Duration::from_secs(5);

pub struct Answering {
    pub host: Arc<dyn ChatFallbackHost>,
    pub key: ChatKey,
    pub head: AnswerHead,
    pub events: BoxStream<'static, Result<Vec<u8>, String>>,
    pub turn: RunningTurn,
    /// See [`LocalMessage::beside`].
    pub beside: Vec<String>,
    /// Shown when the answer fails before its first word.
    pub failure_text: String,
}

/// Runs a store call off the async threads.
pub async fn with_store<T: Send + 'static>(
    host: &Arc<dyn ChatFallbackHost>,
    act: impl FnOnce(&dyn ChatTurnStore) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let host = host.clone();
    tokio::task::spawn_blocking(move || act(host.store()))
        .await
        .map_err(|error| error.to_string())?
}

pub fn has_text(message: &Value) -> bool {
    message["content"]["parts"]
        .as_array()
        .is_some_and(|parts| parts.iter().any(|part| part.as_str() != Some("")))
}

impl Answering {
    /// The answer runs on even if Desktop closes the stream, as it does on
    /// ChatGPT's side: only a stop request ends it. Reopening the chat then
    /// shows the whole answer.
    pub fn start(self) -> impl Stream<Item = Result<Bytes, Infallible>> + Send {
        let (to_desktop, mut events) = mpsc::unbounded_channel();
        tokio::spawn(self.run(to_desktop));
        futures_util::stream::poll_fn(move |context| events.poll_recv(context)).map(Ok)
    }

    async fn run(self, to_desktop: mpsc::UnboundedSender<Bytes>) {
        let Self {
            host,
            key,
            head,
            mut events,
            mut turn,
            beside,
            failure_text,
        } = self;
        let keeper = Keeper {
            host,
            key,
            head: head.clone(),
            beside,
        };
        let pass_on = |bytes: Vec<u8>| {
            if !bytes.is_empty() {
                let _ = to_desktop.send(Bytes::from(bytes));
            }
        };
        let mut answer = AnswerStream::new(head);
        pass_on(answer.open());
        let mut save_tick = tokio::time::interval(SAVE_EVERY);
        save_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut keepalive = tokio::time::interval(KEEPALIVE_EVERY);
        keepalive.reset();
        let mut last_byte = Instant::now();
        let mut unsaved = false;
        let stopped = loop {
            tokio::select! {
                biased;
                _ = turn.stopped() => break true,
                _ = save_tick.tick(), if unsaved => {
                    keeper.save(answer.message(false), LocalMessageState::Streaming).await;
                    unsaved = false;
                }
                _ = keepalive.tick() => {
                    if last_byte.elapsed() > SILENCE_LIMIT {
                        answer.cut("the upstream went silent");
                        break false;
                    }
                    pass_on(KEEPALIVE.to_vec());
                }
                event = events.next() => {
                    last_byte = Instant::now();
                    match event {
                        Some(Ok(bytes)) => {
                            pass_on(answer.push(&bytes));
                            unsaved = true;
                        }
                        Some(Err(reason)) => answer.cut(&reason),
                        None if answer.end().is_none() => answer.cut("the upstream closed early"),
                        None => {}
                    }
                    if answer.end().is_some() {
                        break false;
                    }
                }
            }
        };
        // Desktop reads the history again as soon as it sees the end, so the
        // text is stored and the turn over before the closing events go out.
        let state = match answer.end() {
            Some(AnswerEnd::Complete) if !stopped => LocalMessageState::Complete,
            _ => LocalMessageState::Interrupted,
        };
        keeper.save(answer.message(stopped), state).await;
        drop(events);
        drop(turn);
        if stopped {
            let _ = tokio::time::timeout(STOP_GRACE, to_desktop.closed()).await;
            return;
        }
        match answer.end() {
            Some(AnswerEnd::Failed(reason)) => {
                log::warn!("[ChatFallback] the answer failed: {reason}");
                pass_on(error_stream(&failure_text));
            }
            _ => pass_on(answer.close()),
        }
    }
}

struct Keeper {
    host: Arc<dyn ChatFallbackHost>,
    key: ChatKey,
    head: AnswerHead,
    beside: Vec<String>,
}

impl Keeper {
    /// An answer without a word is not kept: the question alone is what a
    /// later retry needs.
    async fn save(&self, message: Value, state: LocalMessageState) {
        if !has_text(&message) {
            return;
        }
        let message = LocalMessage {
            id: self.head.answer_id.clone(),
            parent_id: self.head.question_id.clone(),
            conversation_id: self.key.conversation_id.clone(),
            sequence: 0,
            message,
            state,
            write_attempts: 0,
            sent: false,
            standing: Standing::Current,
            beside: self.beside.clone(),
        };
        let owner = self.key.owner.clone();
        let saved = with_store(&self.host, move |store| store.save(&owner, &message)).await;
        if let Err(error) = saved {
            log::warn!("[ChatFallback] could not store an answer: {error}");
        }
    }
}
