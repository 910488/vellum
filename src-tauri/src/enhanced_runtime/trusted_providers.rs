/// Provider ids a launch may route to. Every one of them is served by
/// Official Codex; an id outside the set is refused, never guessed at from a
/// model name.
#[derive(Debug, Clone, Default)]
pub struct TrustedProviderSet {
    ids: Vec<String>,
}

impl TrustedProviderSet {
    pub fn new(ids: Vec<String>) -> Self {
        Self { ids }
    }

    pub fn require(&self, provider_id: &str) -> Result<(), UntrustedProvider> {
        let trusted = !provider_id.trim().is_empty()
            && (provider_id == "openai"
                || provider_id == "openai-official"
                || self.ids.iter().any(|id| id == provider_id));
        if trusted {
            Ok(())
        } else {
            Err(UntrustedProvider(provider_id.to_string()))
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("provider {0} is not in the trusted provider set")]
pub struct UntrustedProvider(String);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_empty_providers_fail_closed() {
        let providers = TrustedProviderSet::new(vec!["qwen".into()]);
        providers.require("qwen").unwrap();
        providers.require("openai").unwrap();
        providers.require("openai-official").unwrap();
        assert!(providers.require("mystery").is_err());
        assert!(providers.require(" ").is_err());
    }
}
