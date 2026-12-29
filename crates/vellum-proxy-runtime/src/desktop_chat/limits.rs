//! Tells when the signed-in account is out of quota, and takes the resulting
//! chat blocks out of what Desktop reads.

use serde_json::Value;

/// What one server answer said about the signed-in account's quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaReading {
    Available,
    Exhausted { resets_at_ms: Option<i64> },
}

/// Reads an unmodified `/wham/usage` body. `None` when it does not say.
pub fn read_usage(_usage: &Value, _now_ms: i64) -> Option<QuotaReading> {
    None
}

/// Reads the message block of a `/conversation/init` answer or a
/// `conversation_detail_metadata` event, before [`clear_quota_blocks`].
pub fn read_quota_block(_detail: &Value, _now_ms: i64) -> Option<QuotaReading> {
    None
}

/// Removes the blocks that only mean "this account is out of messages".
/// Returns whether anything changed.
pub fn clear_quota_blocks(_detail: &mut Value) -> bool {
    false
}

/// Whether a non-2xx answer to a send is a quota refusal.
pub fn read_refusal_body(_status: u16, _body: &[u8], _now_ms: i64) -> Option<QuotaReading> {
    None
}

/// What the start of a 200 send stream turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamStart {
    /// Not enough events yet.
    Undecided,
    /// A real answer has begun, or the refusal is not about quota.
    Answering,
    QuotaRefusal(QuotaReading),
}

/// Judges the events received so far, all of them from the first byte on.
pub fn read_stream_start(_received: &[u8], _now_ms: i64) -> StreamStart {
    StreamStart::Answering
}

/// Clears quota blocks in the `conversation_detail_metadata` events of a
/// stream that is otherwise passed on byte for byte.
#[derive(Default)]
pub struct StreamBlockFilter {
    _pending: Vec<u8>,
}

impl StreamBlockFilter {
    /// Returns what can be passed on now, and any block it saw.
    pub fn push(&mut self, chunk: &[u8], _now_ms: i64) -> (Vec<u8>, Option<QuotaReading>) {
        (chunk.to_vec(), None)
    }

    /// Returns bytes still held back when the stream ends.
    pub fn finish(&mut self) -> Vec<u8> {
        Vec::new()
    }
}
