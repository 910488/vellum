//! Lays local messages over the history the server returns, and works out
//! which of them the next send has to write back.

use serde_json::Value;

use super::types::LocalMessage;

/// What laying the local messages over one history answer did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Overlaid {
    /// Whether the history now differs from what the server sent.
    pub changed: bool,
    /// Local ids the server returned itself. They need no overlay any more.
    pub confirmed: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayError {
    /// The message the local ones follow is not on this page. Desktop falls
    /// back to the full history when the page request fails.
    AnchorNotOnPage,
    /// Not a history shape this module knows.
    UnknownShape,
}

/// `GET /conversations/{id}?num_turns=N`: a flat `messages` list, newest last.
pub fn overlay_page(
    _history: &mut Value,
    _local: &[LocalMessage],
) -> Result<Overlaid, OverlayError> {
    Ok(Overlaid::default())
}

/// `GET /conversation/{id}`: the whole tree in `mapping`.
pub fn overlay_mapping(
    _history: &mut Value,
    _local: &[LocalMessage],
) -> Result<Overlaid, OverlayError> {
    Ok(Overlaid::default())
}

/// The messages from the first one down to `leaf_id`, oldest first, from a
/// `mapping` history that has already been overlaid.
pub fn path_to(_history: &Value, _leaf_id: &str) -> Option<Vec<Value>> {
    None
}

/// A send that carries the missing turns along.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteBack {
    /// The rewritten request body.
    pub body: Value,
    /// Local ids it carries.
    pub carried: Vec<String>,
}

/// Rewrites a send so the server also receives the local messages it lacks.
///
/// `history` is the overlaid `mapping` history. It is only needed when the
/// send's parent is a server message; the caller may pass `None` otherwise.
/// Returns `None` when the send needs nothing written back.
pub fn write_back(
    _body: &Value,
    _local: &[LocalMessage],
    _history: Option<&Value>,
) -> Option<WriteBack> {
    None
}
