//! Remembers whether the signed-in account can still chat, from what
//! Desktop's own traffic said about it.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use super::limits::{QuotaReading, Refusal};
use super::send::ChatKind;

/// How long an account counts as out when nobody said until when.
const UNKNOWN_RESET_MS: i64 = 10 * 60 * 1000;

#[derive(Default)]
pub struct QuotaBook {
    accounts: Mutex<HashMap<String, Account>>,
}

/// Until when something is used up. Nothing is known to be without an entry.
#[derive(Default)]
struct Account {
    chats: HashMap<ChatKind, i64>,
    /// By the name of the chat model.
    models: HashMap<String, i64>,
    /// `/wham/usage`. Chats go on without it, so it only helps to understand a
    /// refusal.
    usage: Option<i64>,
}

fn out_until(reading: QuotaReading, now_ms: i64) -> Option<i64> {
    match reading {
        QuotaReading::Available => None,
        QuotaReading::Exhausted { resets_at_ms } => {
            Some(resets_at_ms.unwrap_or(now_ms + UNKNOWN_RESET_MS))
        }
    }
}

impl QuotaBook {
    /// What a chat answer said about messages in general. Returns whether the
    /// account has just run out.
    pub fn note_chat(
        &self,
        owner: &str,
        kind: ChatKind,
        reading: QuotaReading,
        now_ms: i64,
    ) -> bool {
        self.with(owner, |account| {
            let before = match out_until(reading, now_ms) {
                Some(until) => account.chats.insert(kind, until),
                None => {
                    account.chats.remove(&kind);
                    return false;
                }
            };
            before.is_none_or(|until| until <= now_ms)
        })
    }

    pub fn note_refusal(
        &self,
        owner: &str,
        kind: ChatKind,
        model: &str,
        refusal: Refusal,
        now_ms: i64,
    ) {
        let until = refusal.resets_at_ms.unwrap_or(now_ms + UNKNOWN_RESET_MS);
        self.with(owner, |account| {
            if refusal.is_for_one_model {
                account.models.insert(model.to_string(), until);
            } else {
                account.chats.insert(kind, until);
            }
        });
    }

    pub fn note_usage(&self, owner: &str, reading: QuotaReading, now_ms: i64) {
        self.with(owner, |account| account.usage = out_until(reading, now_ms));
    }

    pub fn is_out(&self, owner: &str, kind: ChatKind, model: &str, now_ms: i64) -> bool {
        self.with(owner, |account| {
            let until = account.chats.get(&kind).max(account.models.get(model));
            until.is_some_and(|until| *until > now_ms)
        })
    }

    pub fn usage_is_out(&self, owner: &str, now_ms: i64) -> bool {
        self.with(owner, |account| {
            account.usage.is_some_and(|until| until > now_ms)
        })
    }

    fn with<T>(&self, owner: &str, act: impl FnOnce(&mut Account) -> T) -> T {
        let mut accounts = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        act(accounts.entry(owner.to_string()).or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::ChatKind::{Plain, Work};
    use super::*;

    const OUT: QuotaReading = QuotaReading::Exhausted {
        resets_at_ms: Some(100_000),
    };

    #[test]
    fn an_account_is_out_until_its_reset() {
        let book = QuotaBook::default();
        assert!(!book.is_out("a", Plain, "auto", 0));
        assert!(book.note_chat("a", Plain, OUT, 1_000));
        assert!(!book.note_chat("a", Plain, OUT, 2_000), "known already");
        assert!(book.note_chat("a", Plain, OUT, 100_000), "a new block");
        book.note_chat("a", Plain, OUT, 1_000);
        assert!(book.is_out("a", Plain, "auto", 99_999));
        assert!(!book.is_out("a", Plain, "auto", 100_000));
        assert!(!book.is_out("b", Plain, "auto", 1_000));
        assert!(!book.note_chat("a", Plain, QuotaReading::Available, 2_000));
        assert!(!book.is_out("a", Plain, "auto", 2_000));
    }

    #[test]
    fn an_unknown_reset_is_tried_again_after_a_while() {
        let book = QuotaBook::default();
        book.note_chat(
            "a",
            Plain,
            QuotaReading::Exhausted { resets_at_ms: None },
            0,
        );
        book.note_refusal("b", Plain, "auto", Refusal::default(), 0);
        for account in ["a", "b"] {
            assert!(book.is_out(account, Plain, "auto", UNKNOWN_RESET_MS - 1));
            assert!(!book.is_out(account, Plain, "auto", UNKNOWN_RESET_MS));
        }
    }

    #[test]
    fn used_up_codex_usage_does_not_stop_chats() {
        let book = QuotaBook::default();
        book.note_usage("a", OUT, 1_000);
        assert!(!book.is_out("a", Plain, "auto", 1_000));
        assert!(book.usage_is_out("a", 1_000));
        assert!(!book.usage_is_out("a", 100_000));
        book.note_usage("a", QuotaReading::Available, 2_000);
        assert!(!book.usage_is_out("a", 2_000));
    }

    #[test]
    fn work_chats_and_plain_ones_run_out_separately() {
        let book = QuotaBook::default();
        book.note_chat("a", Work, OUT, 1_000);
        assert!(book.is_out("a", Work, "auto", 1_000));
        assert!(!book.is_out("a", Plain, "auto", 1_000));
        // A plain chat was opened in between.
        book.note_chat("a", Plain, QuotaReading::Available, 2_000);
        assert!(book.is_out("a", Work, "auto", 2_000));
        book.note_refusal("a", Plain, "auto", Refusal::default(), 2_000);
        book.note_chat("a", Work, QuotaReading::Available, 3_000);
        assert!(book.is_out("a", Plain, "auto", 3_000));
        assert!(!book.is_out("a", Work, "auto", 3_000));
    }

    #[test]
    fn a_used_up_model_leaves_the_others() {
        let book = QuotaBook::default();
        let capped = Refusal {
            resets_at_ms: Some(100_000),
            is_for_one_model: true,
        };
        book.note_refusal("a", Plain, "thinking", capped, 1_000);
        // The account as a whole still has messages.
        book.note_chat("a", Plain, QuotaReading::Available, 2_000);
        assert!(book.is_out("a", Plain, "thinking", 2_000));
        assert!(!book.is_out("a", Plain, "instant", 2_000));
        assert!(!book.is_out("a", Plain, "thinking", 100_000));
    }
}
