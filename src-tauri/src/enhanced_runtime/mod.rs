//! The app-server bridge between Codex Desktop and Official Codex.
//!
//! Desktop starts the bridge through `CODEX_CLI_PATH`, and the bridge serves
//! every thread, Official and third-party, from the Official core Desktop
//! ships. This module must not import Canonical compaction, Action Conversion,
//! loop guard, or any other agent-loop implementation: the bridge routes
//! App Server traffic and never changes what a turn does.
//!
//! The module and its directory on disk keep the name `enhanced_runtime` from
//! the time it also ran a second core, because installed launches, leases and
//! bindings are found by that path.

pub mod app_server_bridge;
mod artifact_digests;
pub(crate) mod atomic;
pub mod attestation;
pub mod backend_relay;
mod binding_store;
mod bridge_journal;
mod child_reaper;
pub mod contracts;
pub(crate) mod desktop_manager;
pub mod env_lease;
pub(crate) mod handoff_inject;
pub mod launch_manifest;
mod model_provider_map;
pub mod observations;
pub mod official_drift;
pub mod process_info;
pub mod steer_repair;
mod trusted_providers;
#[cfg(any(target_os = "macos", test))]
pub mod macos_send_repair;

pub use attestation::{
    AttestationError, AttestationWriter, BridgeAttestationV1, BridgeLifecycle, ChildAttestation,
};
pub use binding_store::{BindingStoreError, ThreadRuntimeBindingStore};
pub use desktop_manager::{
    adopted_by_codex_desktop, desktop_runtime_status, live_bridge_attestation, observed_launch,
    packaged_bridge_executable, release_desktop_launch, superseded_launch_repair,
    sync_desktop_launch, DesktopBridgeStatus, DesktopLaunchDesire, DesktopRuntimeLaunch,
    DesktopRuntimeManagerError, DesktopRuntimeStatus,
};
pub use launch_manifest::{
    LaunchManifestError, LaunchManifestV1, RuntimeBinaryIdentity, LAUNCH_MANIFEST_ENV,
};
pub use model_provider_map::{
    ModelProviderRoute, TrustedModelProviderMap, MODEL_PROVIDER_MAP_SCHEMA_VERSION,
};
pub use process_info::pid_is_alive;
pub use trusted_providers::{TrustedProviderSet, UntrustedProvider};

pub const BINDING_VERSION: u16 = 1;

/// Which core a stored binding was written for. New bindings are always
/// Official; `EnhancedCodex` is only read back from bindings that earlier
/// versions stored, and Official serves those threads too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionPlane {
    OfficialCodex,
    EnhancedCodex,
}

impl ExecutionPlane {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OfficialCodex => "official-codex",
            Self::EnhancedCodex => "enhanced-codex",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "official-codex" | "OfficialCodex" => Some(Self::OfficialCodex),
            "enhanced-codex" | "EnhancedCodex" => Some(Self::EnhancedCodex),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadRuntimeBinding {
    pub binding_version: u16,
    pub thread_id: String,
    pub plane: ExecutionPlane,
    pub runtime_digest: String,
    pub provider_id: String,
    pub model_id: String,
    pub native_thread_id: String,
    pub created_at: i64,
}

impl ThreadRuntimeBinding {
    pub fn new(
        thread_id: impl Into<String>,
        plane: ExecutionPlane,
        runtime_digest: impl Into<String>,
        provider_id: impl Into<String>,
        model_id: impl Into<String>,
        native_thread_id: impl Into<String>,
        created_at: i64,
    ) -> Self {
        Self {
            binding_version: BINDING_VERSION,
            thread_id: thread_id.into(),
            plane,
            runtime_digest: runtime_digest.into(),
            provider_id: provider_id.into(),
            model_id: model_id.into(),
            native_thread_id: native_thread_id.into(),
            created_at,
        }
    }
}

#[cfg(test)]
mod isolation_tests {
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn enhanced_runtime_does_not_import_legacy_agent_logic() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/enhanced_runtime");
        let forbidden = [
            "crate::compaction",
            "crate::continuation",
            "crate::loop_guard",
            "crate::harness",
            "canonical_v2",
            "action_conversion",
            "semantic_frontier",
            "rolling_local",
            "vellum_proxy_runtime",
        ];
        visit(&root, &forbidden);
    }

    fn visit(dir: &PathBuf, forbidden: &[&str]) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, forbidden);
                continue;
            }
            if path.file_name().and_then(|value| value.to_str()) == Some("mod.rs") {
                continue;
            }
            if path.extension().and_then(|value| value.to_str()) != Some("rs") {
                continue;
            }
            let source = fs::read_to_string(&path).unwrap();
            for needle in forbidden {
                assert!(
                    !source.contains(needle),
                    "{} must not import {needle}",
                    path.display()
                );
            }
        }
    }
}
