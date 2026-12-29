//! Chooses the Codex model that stands in for a chat model.

/// A model the pool can run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolModel {
    pub slug: String,
    pub efforts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenModel {
    pub slug: String,
    pub effort: Option<String>,
}

/// `available` is in the catalog's own order, preferred first. `None` only
/// when it is empty.
pub fn choose_model(
    _chat_model: &str,
    _thinking_effort: Option<&str>,
    _available: &[PoolModel],
) -> Option<ChosenModel> {
    None
}
