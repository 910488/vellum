//! ChatGPT's answer to a send, held back until it is clear whether it refuses
//! for lack of quota. Nothing has reached Desktop until then.

use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::{stream, Stream, StreamExt};
use tokio::time::Instant;

use super::limits::{
    is_no_quota_matter, read_refusal_body, read_stream_start, Refusal, StreamBlockFilter,
    StreamStart,
};
use super::now_ms;
use super::quota::QuotaBook;
use super::send::ChatKind;
use crate::desktop_backend::{bad_gateway, response_headers};

/// How long an answer is held back at most.
const HOLD_LIMIT: Duration = Duration::from_secs(15);

pub enum Held {
    /// Out of quota. The response is what ChatGPT said, still unsent.
    Refused(Refusal, Response),
    /// ChatGPT does not take the request as it is.
    Rejected(Response),
    Passed(Response),
}

/// Where the blocks found in a stream are noted, for which owner and for which
/// kind of chat.
pub type BlockFilter = (Arc<QuotaBook>, String, ChatKind);

/// Watches the start of a readable answer. With a filter, quota blocks are
/// taken out of the rest on the way: Desktop keeps one it saw in a stream until
/// its reset time, whatever it reads later.
pub async fn hold(
    mut upstream: reqwest::Response,
    usage_is_out: bool,
    filter: Option<BlockFilter>,
) -> Held {
    let status = upstream.status();
    let head = (status, response_headers(upstream.headers(), true));
    if !status.is_success() {
        return match upstream.bytes().await {
            Ok(body) => judge_error(head, body, usage_is_out),
            Err(error) => Held::Passed(bad_gateway(&error)),
        };
    }
    let mut received = Vec::new();
    let deadline = Instant::now() + HOLD_LIMIT;
    loop {
        match tokio::time::timeout_at(deadline, upstream.chunk()).await {
            Ok(Ok(Some(chunk))) => received.extend_from_slice(&chunk),
            Ok(Ok(None)) | Err(_) => break,
            Ok(Err(error)) if received.is_empty() => return Held::Passed(bad_gateway(&error)),
            // Desktop can resume an answer whose beginning it has.
            Ok(Err(error)) => {
                let bytes = stream::iter([Ok(received.into()), Err(error)]);
                return Held::Passed(pass_on(head, bytes, filter));
            }
        }
        match read_stream_start(&received, now_ms()) {
            StreamStart::Undecided => {}
            StreamStart::Answering => break,
            StreamStart::QuotaRefusal(refusal) => {
                return Held::Refused(refusal, pass_on(head, all_of(received, upstream), None))
            }
        }
    }
    Held::Passed(pass_on(head, all_of(received, upstream), filter))
}

fn judge_error(head: (StatusCode, HeaderMap), body: Bytes, usage_is_out: bool) -> Held {
    let status = head.0;
    // The exact form of a refusal has not been seen for every plan. A 429 while
    // the account's usage is known to be spent is one, unless it says otherwise.
    let is_unnamed_refusal =
        usage_is_out && status == StatusCode::TOO_MANY_REQUESTS && !is_no_quota_matter(&body);
    let refusal = read_refusal_body(status.as_u16(), &body, now_ms())
        .or(is_unnamed_refusal.then(Refusal::default));
    let response = respond(head, Body::from(body));
    if let Some(refusal) = refusal {
        return Held::Refused(refusal, response);
    }
    log::info!("[ChatFallback] ChatGPT refused a message with status {status}, not for quota");
    match status.as_u16() {
        400 | 404 | 409 | 413 | 422 => Held::Rejected(response),
        _ => Held::Passed(response),
    }
}

fn all_of(
    received: Vec<u8>,
    rest: reqwest::Response,
) -> impl Stream<Item = reqwest::Result<Bytes>> + Send + 'static {
    let start = (!received.is_empty()).then(|| Ok(received.into()));
    stream::iter(start).chain(rest.bytes_stream())
}

fn pass_on(
    head: (StatusCode, HeaderMap),
    bytes: impl Stream<Item = reqwest::Result<Bytes>> + Send + 'static,
    filter: Option<BlockFilter>,
) -> Response {
    let body = match filter {
        Some(filter) => Body::from_stream(without_blocks(bytes, filter)),
        None => Body::from_stream(bytes),
    };
    respond(head, body)
}

fn respond((status, headers): (StatusCode, HeaderMap), body: Body) -> Response {
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = headers;
    response
}

fn without_blocks(
    upstream: impl Stream<Item = reqwest::Result<Bytes>> + Send + 'static,
    (quota, owner, kind): BlockFilter,
) -> impl Stream<Item = reqwest::Result<Bytes>> + Send {
    async_stream::stream! {
        let mut filter = StreamBlockFilter::new(kind);
        futures_util::pin_mut!(upstream);
        while let Some(chunk) = upstream.next().await {
            match chunk {
                Ok(chunk) => {
                    let now = now_ms();
                    let (bytes, reading) = filter.push(&chunk, now);
                    if let Some(reading) = reading {
                        quota.note_chat(&owner, kind, reading, now);
                    }
                    if !bytes.is_empty() {
                        yield Ok(Bytes::from(bytes));
                    }
                }
                Err(error) => {
                    let rest = filter.finish();
                    if !rest.is_empty() {
                        yield Ok(Bytes::from(rest));
                    }
                    yield Err(error);
                    return;
                }
            }
        }
        let rest = filter.finish();
        if !rest.is_empty() {
            yield Ok(Bytes::from(rest));
        }
    }
}
