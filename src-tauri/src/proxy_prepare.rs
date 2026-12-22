//! Reusable proxy prepare, separate from the start transaction.
//!
//! Prepare validates the live executable, Codex capability discovery, and a
//! settings fingerprint. The start transaction
//! must not repeat those stages when the captured identities still match.

use crate::error::{AppError, AppResult};
use crate::state::AppState;
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::watch;
use vellum_proxy_runtime::ArtifactIdentity;

#[derive(Debug, Clone)]
pub struct PrepareStage {
    pub name: &'static str,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone)]
pub struct PrepareSnapshot {
    pub executable: Option<ArtifactIdentity>,
    pub protocol_version: String,
    pub settings_fingerprint: String,
    pub capability_ok: bool,
    pub capability_ran: bool,
    pub catalog_ran: bool,
    pub stages: Vec<PrepareStage>,
}

impl PrepareSnapshot {
    pub fn still_valid<H: PrepareHost + ?Sized>(&self, host: &H) -> bool {
        let executable_ok = match (&self.executable, host.executable_path()) {
            (None, None) => true,
            (Some(identity), Some(path)) if identity.path == path => identity.still_matches(),
            _ => false,
        };
        executable_ok
            && self.protocol_version == host.protocol_version()
            && self.settings_fingerprint == host.settings_fingerprint()
    }
}

pub trait PrepareHost: Send + Sync {
    fn executable_path(&self) -> Option<PathBuf>;
    fn protocol_version(&self) -> String;
    fn settings_fingerprint(&self) -> String;
    fn discover_capability(&self) -> Result<(), String>;
    fn precompute_catalog(&self) -> Result<(), String>;
}

const PREPARE_ATTEMPTS: usize = 3;

#[derive(Default)]
pub struct PrepareCoordinator {
    cached: Option<Arc<PrepareSnapshot>>,
}

impl PrepareCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Run or reuse prepare. Concurrent callers share this mutex at the
    /// AppState layer, so the same runtime is not validated twice in parallel.
    pub async fn prepare<H: PrepareHost + ?Sized>(
        &mut self,
        host: &H,
        cancel: watch::Receiver<bool>,
    ) -> AppResult<Arc<PrepareSnapshot>> {
        self.prepare_with_progress(host, cancel, |_, _| {}).await
    }

    pub async fn prepare_with_progress<H: PrepareHost + ?Sized>(
        &mut self,
        host: &H,
        cancel: watch::Receiver<bool>,
        mut progress: impl FnMut(&str, u64),
    ) -> AppResult<Arc<PrepareSnapshot>> {
        if let Some(cached) = &self.cached {
            if !*cancel.borrow() && cached.still_valid(host) {
                return Ok(Arc::clone(cached));
            }
        }
        // The fingerprint reads Codex's model cache, which Codex rewrites on
        // its own schedule (a freshly started app-server refreshes it within
        // seconds). A change mid-prepare is a reason to prepare again, not to
        // fail a Start nobody is watching, such as the resume after an update.
        for _ in 0..PREPARE_ATTEMPTS {
            let snapshot = run_prepare(host, cancel.clone(), &mut progress).await?;
            if snapshot.settings_fingerprint != host.settings_fingerprint() {
                log::info!("[Proxy] settings changed during prepare; preparing again");
                continue;
            }
            let snapshot = Arc::new(snapshot);
            self.cached = Some(Arc::clone(&snapshot));
            return Ok(snapshot);
        }
        Err(AppError::Message(
            "proxy settings kept changing during prepare; retry Start".into(),
        ))
    }

    pub fn invalidate(&mut self) {
        self.cached = None;
    }
}

async fn run_prepare<H: PrepareHost + ?Sized>(
    host: &H,
    cancel: watch::Receiver<bool>,
    mut progress: impl FnMut(&str, u64),
) -> AppResult<PrepareSnapshot> {
    fail_if_cancelled(&cancel)?;
    let fingerprint = host.settings_fingerprint();
    let mut stages = Vec::new();
    let started = Instant::now();
    progress("discovery", 0);

    let executable = if let Some(path) = host.executable_path() {
        let path = path.clone();
        Some(
            tokio::task::spawn_blocking(move || ArtifactIdentity::capture(&path))
                .await
                .map_err(|error| AppError::Message(format!("prepare join failed: {error}")))?
                .map_err(|error| {
                    AppError::Message(format!("cannot identify Codex runtime: {error}"))
                })?,
        )
    } else {
        None
    };
    stages.push(PrepareStage {
        name: "discovery",
        elapsed_ms: started.elapsed().as_millis() as u64,
    });
    fail_if_cancelled(&cancel)?;

    let cap_started = Instant::now();
    progress("capability", 0);
    host.discover_capability().map_err(AppError::Message)?;
    stages.push(PrepareStage {
        name: "capability",
        elapsed_ms: cap_started.elapsed().as_millis() as u64,
    });
    fail_if_cancelled(&cancel)?;

    let catalog_started = Instant::now();
    progress("catalog", 0);
    host.precompute_catalog().map_err(AppError::Message)?;
    stages.push(PrepareStage {
        name: "catalog",
        elapsed_ms: catalog_started.elapsed().as_millis() as u64,
    });
    fail_if_cancelled(&cancel)?;

    Ok(PrepareSnapshot {
        executable,
        protocol_version: host.protocol_version(),
        settings_fingerprint: fingerprint,
        capability_ok: true,
        capability_ran: true,
        catalog_ran: true,
        stages,
    })
}

fn fail_if_cancelled(cancel: &watch::Receiver<bool>) -> AppResult<()> {
    if *cancel.borrow() {
        Err(AppError::Message("user stopped proxy".into()))
    } else {
        Ok(())
    }
}

pub fn settings_fingerprint(state: &AppState) -> String {
    let mut hasher = Sha256::new();
    if let Ok(bytes) = serde_json::to_vec(&state.routes()) {
        hasher.update(bytes);
    }
    if let Ok(bytes) = serde_json::to_vec(&state.model_routes()) {
        hasher.update(bytes);
    }
    if let Ok(bytes) = serde_json::to_vec(&state.subagent_settings()) {
        hasher.update(bytes);
    }
    format!("{:x}", hasher.finalize())
}

/// Production host: real Codex binary and capability discovery.
pub struct DesktopPrepareHost<'a> {
    pub state: &'a AppState,
    pub base_url: String,
}

impl PrepareHost for DesktopPrepareHost<'_> {
    fn executable_path(&self) -> Option<PathBuf> {
        crate::codex::local_codex_candidates()
            .into_iter()
            .find(|path| path.is_file())
    }

    fn protocol_version(&self) -> String {
        vellum_proxy_runtime::PROXY_RUNTIME_VERSION.to_string()
    }

    fn settings_fingerprint(&self) -> String {
        settings_fingerprint(self.state)
    }

    fn discover_capability(&self) -> Result<(), String> {
        crate::codex::ensure_vellum_provider_supported(&self.base_url)
            .map_err(|e| e.to_string())?;
        crate::codex::ensure_native_subagent_supported(&self.state.subagent_settings())
            .map_err(|e| e.to_string())
    }

    fn precompute_catalog(&self) -> Result<(), String> {
        // Prepare can outlive Stop. It must never overwrite the live catalog
        // or its restore snapshot outside the lifecycle transaction.
        Ok(())
    }
}

/// Test double that records which expensive stages actually ran.
#[cfg(test)]
pub struct CountingPrepareHost {
    pub executable: PathBuf,
    pub protocol_version: String,
    pub fingerprint: String,
    pub capability_calls: AtomicU64,
    pub catalog_calls: AtomicU64,
}

#[cfg(test)]
impl CountingPrepareHost {
    pub fn new(dir: &Path) -> Self {
        let executable = dir.join("codex.bin");
        std::fs::write(&executable, b"codex-runtime-v1").unwrap();
        Self {
            executable,
            protocol_version: "test-protocol".into(),
            fingerprint: "settings-v1".into(),
            capability_calls: AtomicU64::new(0),
            catalog_calls: AtomicU64::new(0),
        }
    }
}

#[cfg(test)]
impl PrepareHost for CountingPrepareHost {
    fn executable_path(&self) -> Option<PathBuf> {
        Some(self.executable.clone())
    }
    fn protocol_version(&self) -> String {
        self.protocol_version.clone()
    }
    fn settings_fingerprint(&self) -> String {
        self.fingerprint.clone()
    }
    fn discover_capability(&self) -> Result<(), String> {
        self.capability_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn precompute_catalog(&self) -> Result<(), String> {
        self.catalog_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live_cancel() -> watch::Receiver<bool> {
        let (_tx, rx) = watch::channel(false);
        rx
    }

    #[tokio::test]
    async fn prepare_reuses_snapshot_only_while_identity_matches() {
        let dir = tempfile::tempdir().unwrap();
        let host = CountingPrepareHost::new(dir.path());
        let mut coordinator = PrepareCoordinator::new();
        let first = coordinator.prepare(&host, live_cancel()).await.unwrap();
        assert!(first.capability_ran && first.catalog_ran);
        assert_eq!(host.capability_calls.load(Ordering::SeqCst), 1);

        let second = coordinator.prepare(&host, live_cancel()).await.unwrap();
        assert_eq!(host.capability_calls.load(Ordering::SeqCst), 1);
        assert_eq!(host.catalog_calls.load(Ordering::SeqCst), 1);
        assert!(second.still_valid(&host));

        std::fs::write(&host.executable, b"codex-runtime-v2").unwrap();
        assert!(!second.still_valid(&host));
        let third = coordinator.prepare(&host, live_cancel()).await.unwrap();
        assert_eq!(host.capability_calls.load(Ordering::SeqCst), 2);
        assert!(third.still_valid(&host));
    }

    #[tokio::test]
    async fn protocol_change_forces_reprepare() {
        let dir = tempfile::tempdir().unwrap();
        let mut host = CountingPrepareHost::new(dir.path());
        let mut coordinator = PrepareCoordinator::new();
        let first = coordinator.prepare(&host, live_cancel()).await.unwrap();
        host.protocol_version = "other".into();
        assert!(!first.still_valid(&host));
    }

    #[tokio::test]
    async fn cancelled_prepare_does_not_cache() {
        let dir = tempfile::tempdir().unwrap();
        let host = CountingPrepareHost::new(dir.path());
        let mut coordinator = PrepareCoordinator::new();
        let (tx, rx) = watch::channel(true);
        drop(tx);
        let err = coordinator.prepare(&host, rx).await.unwrap_err();
        assert!(err.to_string().contains("user stopped proxy"));
        assert!(coordinator.cached.is_none());
    }

    /// Reports a new fingerprint for the first `drifting_reads` reads.
    struct DriftingHost {
        inner: CountingPrepareHost,
        reads: AtomicU64,
        drifting_reads: u64,
    }

    impl PrepareHost for DriftingHost {
        fn executable_path(&self) -> Option<PathBuf> {
            self.inner.executable_path()
        }
        fn protocol_version(&self) -> String {
            self.inner.protocol_version()
        }
        fn settings_fingerprint(&self) -> String {
            let read = self.reads.fetch_add(1, Ordering::SeqCst);
            format!("settings-{}", read.min(self.drifting_reads))
        }
        fn discover_capability(&self) -> Result<(), String> {
            self.inner.discover_capability()
        }
        fn precompute_catalog(&self) -> Result<(), String> {
            self.inner.precompute_catalog()
        }
    }

    #[tokio::test]
    async fn settings_that_change_once_during_prepare_are_prepared_again() {
        let dir = tempfile::tempdir().unwrap();
        let host = DriftingHost {
            inner: CountingPrepareHost::new(dir.path()),
            reads: AtomicU64::new(0),
            drifting_reads: 1,
        };
        let mut coordinator = PrepareCoordinator::new();
        let snapshot = coordinator.prepare(&host, live_cancel()).await.unwrap();
        assert_eq!(host.inner.capability_calls.load(Ordering::SeqCst), 2);
        assert!(snapshot.still_valid(&host));
        assert!(coordinator.cached.is_some());
    }

    #[tokio::test]
    async fn settings_that_keep_changing_fail_prepare_without_caching() {
        let dir = tempfile::tempdir().unwrap();
        let host = DriftingHost {
            inner: CountingPrepareHost::new(dir.path()),
            reads: AtomicU64::new(0),
            drifting_reads: u64::MAX,
        };
        let mut coordinator = PrepareCoordinator::new();
        let err = coordinator.prepare(&host, live_cancel()).await.unwrap_err();
        assert!(err.to_string().contains("kept changing"));
        assert_eq!(
            host.inner.capability_calls.load(Ordering::SeqCst),
            PREPARE_ATTEMPTS as u64
        );
        assert!(coordinator.cached.is_none());
    }
}
