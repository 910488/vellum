//! Remembers whether the signed-in account can still chat, from what
//! Desktop's own traffic said about it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use super::limits::QuotaReading;

/// How long an account counts as out when nobody said until when.
const UNKNOWN_RESET_MS: i64 = 10 * 60 * 1000;

#[derive(Default)]
pub struct QuotaBook {
    accounts: Mutex<HashMap<String, Account>>,
}

#[derive(Default)]
struct Account {
    /// The last thing a chat answer said. It decides: this is about chats.
    chat: Option<Seen>,
    /// `/wham/usage` covers Codex as well, so it only fills in for a chat
    /// reading that is older than the moment usage ran out.
    usage: Option<Seen>,
}

#[derive(Clone, Copy)]
struct Seen {
    out_until_ms: Option<i64>,
    at_ms: i64,
}

impl Seen {
    fn new(reading: QuotaReading, now_ms: i64) -> Self {
        Self {
            out_until_ms: match reading {
                QuotaReading::Available => None,
                QuotaReading::Exhausted { resets_at_ms } => {
                    Some(resets_at_ms.unwrap_or(now_ms + UNKNOWN_RESET_MS))
                }
            },
            at_ms: now_ms,
        }
    }

    fn is_out(&self, now_ms: i64) -> bool {
        self.out_until_ms.is_some_and(|until| until > now_ms)
    }
}

impl QuotaBook {
    pub fn note_chat(&self, owner: &str, reading: QuotaReading, now_ms: i64) {
        self.with(owner, |account| {
            account.chat = Some(Seen::new(reading, now_ms))
        });
    }

    pub fn note_usage(&self, owner: &str, reading: QuotaReading, now_ms: i64) {
        self.with(owner, |account| {
            let mut seen = Seen::new(reading, now_ms);
            // Desktop polls usage. The time it ran out is what compares with a
            // chat reading, not the time of the latest poll.
            if let Some(before) = account.usage.filter(|before| before.is_out(now_ms)) {
                if seen.is_out(now_ms) {
                    seen.at_ms = before.at_ms;
                }
            }
            account.usage = Some(seen);
        });
    }

    pub fn is_out(&self, owner: &str, now_ms: i64) -> bool {
        self.with(owner, |account| match account.chat {
            Some(chat) if chat.is_out(now_ms) => true,
            Some(chat) => account
                .usage
                .is_some_and(|usage| usage.is_out(now_ms) && usage.at_ms > chat.at_ms),
            None => account.usage.is_some_and(|usage| usage.is_out(now_ms)),
        })
    }

    pub fn usage_is_out(&self, owner: &str, now_ms: i64) -> bool {
        self.with(owner, |account| {
            account.usage.is_some_and(|usage| usage.is_out(now_ms))
        })
    }

    fn with<T>(&self, owner: &str, act: impl FnOnce(&mut Account) -> T) -> T {
        let mut accounts = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        act(accounts.entry(owner.to_string()).or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUT: QuotaReading = QuotaReading::Exhausted {
        resets_at_ms: Some(100_000),
    };

    #[test]
    fn an_account_is_out_until_its_reset() {
        let book = QuotaBook::default();
        assert!(!book.is_out("a", 0));
        book.note_chat("a", OUT, 1_000);
        assert!(book.is_out("a", 99_999));
        assert!(!book.is_out("a", 100_000));
        assert!(!book.is_out("b", 1_000));
    }

    #[test]
    fn an_unknown_reset_is_tried_again_after_a_while() {
        let book = QuotaBook::default();
        book.note_chat("a", QuotaReading::Exhausted { resets_at_ms: None }, 0);
        assert!(book.is_out("a", UNKNOWN_RESET_MS - 1));
        assert!(!book.is_out("a", UNKNOWN_RESET_MS));
    }

    #[test]
    fn a_chat_answer_newer_than_the_usage_limit_decides() {
        let book = QuotaBook::default();
        book.note_chat("a", QuotaReading::Available, 1_000);
        book.note_usage("a", OUT, 2_000);
        assert!(
            book.is_out("a", 2_000),
            "usage ran out after the chat answer"
        );
        book.note_chat("a", QuotaReading::Available, 3_000);
        assert!(!book.is_out("a", 3_000));
        book.note_usage("a", OUT, 4_000);
        assert!(!book.is_out("a", 4_000), "polling again is no news");
        assert!(book.usage_is_out("a", 4_000));
    }

    #[test]
    fn usage_that_recovered_and_ran_out_again_counts_as_news() {
        let book = QuotaBook::default();
        book.note_usage("a", OUT, 1_000);
        book.note_chat("a", QuotaReading::Available, 2_000);
        book.note_usage("a", QuotaReading::Available, 3_000);
        book.note_usage("a", OUT, 4_000);
        assert!(book.is_out("a", 4_000));
    }
}
