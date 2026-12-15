//! Stdio App Server bridge used by Codex Desktop's `CODEX_CLI_PATH` hook.
//!
//! This module only multiplexes the native App Server protocol. It never
//! rewrites prompts, transcripts, tool calls, compaction, or turn semantics.
//!
//! It configures itself from the launch manifest on disk rather than from the
//! environment, because Codex Desktop is a packaged app: whoever starts it
//! does not get to hand it our variables. It also writes the attestation that
//! is the only evidence Vellum accepts for "Enhanced is actually running" —
//! the bridge is the one process that can see both children.

use std::collections::{HashMap, HashSet};
use std::env;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::thread;

use chrono::Utc;
use serde_json::{json, Value};
use vellum_enhanced_codex::{AblationProfile, EnhancedEventKind, EnhancedRuntimeFeatures};

use super::attestation::{AttestationWriter, BridgeAttestationV1, ChildAttestation};
use super::launch_manifest::{LaunchManifestError, LaunchManifestV1, RuntimeBinaryIdentity};
use super::observations::{startup_mark, RuntimeObservations};
use super::official_drift::OfficialSource;
use super::qualification::{
    parse_enhanced_event, parse_enhanced_identity, QualificationJournal,
    ENHANCED_EVENT_NOTIFICATION, ENHANCED_IDENTITY_NOTIFICATION,
};
use super::{
    ExecutionPlane, ThreadRuntimeBinding, ThreadRuntimeBindingStore, TrustedModelProviderMap,
    TrustedProviderSet,
};

#[path = "multiplex.rs"]
mod multiplex;

/// Set on each child so an Enhanced fork can report its own identity back
/// without guessing which plane it was started as.
const PLANE_ENV: &str = "VELLUM_EXECUTION_PLANE";
const DIGEST_ENV: &str = "VELLUM_RUNTIME_DIGEST";
const FEATURE_PROFILE_ENV: &str = "VELLUM_ENHANCED_FEATURE_PROFILE";
/// Compatibility selector consumed by the session hook loader in every
/// Enhanced Core artifact published before the effective-profile contract.
const ABLATION_PROFILE_ENV: &str = "VELLUM_ENHANCED_ABLATION_PROFILE";
const ENHANCED_COMMIT_ENV: &str = "VELLUM_ENHANCED_COMMIT";
const ENHANCED_DEBUG_LOG_ENV: &str = "VELLUM_ENHANCED_DEBUG_LOG";
const LAUNCH_ID_ENV: &str = "VELLUM_LAUNCH_ID";

/// A build without the transport sidecar can expose Remote Control through
/// only one child. Keep that owner on Official Codex: Codex Desktop creates
/// its own conversations there, so assigning the relay to Enhanced makes the
/// phone list the shared on-disk thread and then fail to read or resume its
/// live Official writer.
const FALLBACK_REMOTE_CONTROL_PLANE: ExecutionPlane = ExecutionPlane::OfficialCodex;
const REMOTE_CONTROL_DISABLED_ENV: &str = "CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED";

fn owns_fallback_remote_control(plane: ExecutionPlane) -> bool {
    plane == FALLBACK_REMOTE_CONTROL_PLANE
}

fn configure_fallback_remote_control(
    command: &mut Command,
    plane: ExecutionPlane,
    adopted_by_desktop: bool,
) {
    if !adopted_by_desktop || !owns_fallback_remote_control(plane) {
        command.env(REMOTE_CONTROL_DISABLED_ENV, "1");
    }
}

/// Codex's built-in provider table, which Desktop's threads were recorded
/// under before Vellum routed them.
const BUILTIN_OPENAI_PROVIDER: &str = "openai";

/// The Codex provider table a plane's threads are bound to.
fn plane_model_provider(plane: ExecutionPlane) -> &'static str {
    match plane {
        ExecutionPlane::OfficialCodex => crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME,
        ExecutionPlane::EnhancedCodex => crate::codex::VELLUM_PROVIDER_NAME,
    }
}

/// Tell each child which provider its plane serves.
///
/// Codex 0.167 admits input only when a thread's provider is the one the App
/// Server's own config selects, and resume applies the same rule; anything
/// else is answered with `modelProviderMismatch`. Vellum's config selects
/// `vellum` while every Official thread is bound to `vellum-official`, so once
/// Desktop 26.1103 shipped that core, every Official chat stopped at "This chat
/// uses vellum-official, but your current provider is vellum."
///
/// The override is added only when the child's config defines the table.
/// Selecting a provider Codex cannot find fails the whole App Server at
/// startup, which is worse than one thread it refuses.
///
/// Without an Enhanced core, Official also receives third-party threads, and
/// one App Server admits only one provider. Official keeps it.
fn child_model_provider_args(plane: ExecutionPlane, codex_home: &Path) -> Vec<String> {
    let provider = plane_model_provider(plane);
    if !config_defines_model_provider(codex_home, provider) {
        return Vec::new();
    }
    vec!["-c".into(), format!("model_provider=\"{provider}\"")]
}

fn config_defines_model_provider(codex_home: &Path, provider: &str) -> bool {
    std::fs::read_to_string(codex_home.join("config.toml"))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .is_some_and(|config| {
            config
                .get("model_providers")
                .and_then(|providers| providers.get(provider))
                .is_some_and(toml::Value::is_table)
        })
}

struct BridgeStatePaths {
    attestation: PathBuf,
    observations: PathBuf,
    _isolation: Option<tempfile::TempDir>,
}

fn bridge_is_started_by_codex_desktop() -> bool {
    let Some(parent_pid) = super::process_info::own_parent_pid() else {
        return false;
    };
    super::process_info::executable_of(parent_pid)
        .as_deref()
        .is_some_and(super::desktop_manager::is_known_codex_desktop_executable)
}

/// Where Vellum advertises its backend relay, for a bridge that answers
/// Desktop's own `account/read`. Only the bridge Desktop itself started
/// speaks for Desktop's backend; a gate or test run leaves it alone.
fn desktop_backend_relay(manifest: &LaunchManifestV1, adopted_by_desktop: bool) -> Option<PathBuf> {
    adopted_by_desktop
        .then(|| super::backend_relay::advertisement_path_beside(&manifest.attestation_path))
        .flatten()
}

/// Desktop takes its backend origin from an `account/read` response; while
/// Vellum's relay is up, that origin is the relay.
fn route_desktop_backend_to_relay(relay: Option<&Path>, response: &mut Value) {
    let Some(path) = relay else {
        return;
    };
    let Some(result) = response.get_mut("result") else {
        return;
    };
    if let Some(origin) = super::backend_relay::live_relay_origin(path) {
        super::backend_relay::route_workspace_to_relay(result, &origin);
    }
}

fn should_isolate_bridge_state(adopted_by_desktop: bool, canonical_is_live: bool) -> bool {
    !adopted_by_desktop && canonical_is_live
}

fn bridge_state_paths(
    canonical: &Path,
    adopted_by_desktop: bool,
) -> Result<BridgeStatePaths, std::io::Error> {
    let canonical_is_live = BridgeAttestationV1::read(canonical)
        .ok()
        .is_some_and(|attestation| {
            attestation.is_live() && super::desktop_manager::adopted_by_codex_desktop(&attestation)
        });
    if should_isolate_bridge_state(adopted_by_desktop, canonical_is_live) {
        // CODEX_CLI_PATH is user-scoped, so helpers such as Computer Use can
        // invoke this bridge too. Their short-lived App Servers must not
        // overwrite the Desktop bridge's sole live status files.
        let isolation = tempfile::Builder::new()
            .prefix("vellum-transient-bridge-")
            .tempdir()?;
        return Ok(BridgeStatePaths {
            attestation: isolation.path().join("bridge-attestation.json"),
            observations: isolation.path().join("observations.json"),
            _isolation: Some(isolation),
        });
    }
    Ok(BridgeStatePaths {
        attestation: canonical.to_path_buf(),
        observations: canonical.with_file_name("observations.json"),
        _isolation: None,
    })
}

#[derive(Debug, Clone)]
pub struct BridgeConfig {
    pub manifest: LaunchManifestV1,
    pub model_provider_map: TrustedModelProviderMap,
    pub child_args: Vec<String>,
}

impl BridgeConfig {
    pub fn load(manifest_path: &Path, child_args: Vec<String>) -> Result<Self, BridgeError> {
        Self::from_manifest(LaunchManifestV1::read(manifest_path)?, child_args)
    }

    fn from_manifest(
        manifest: LaunchManifestV1,
        child_args: Vec<String>,
    ) -> Result<Self, BridgeError> {
        manifest.verify_on_disk()?;
        startup_mark("binaries verified");
        let model_provider_map = TrustedModelProviderMap::read(&manifest.model_provider_map_path)?;
        Ok(Self {
            manifest,
            model_provider_map,
            child_args,
        })
    }

    fn validate(&self) -> Result<(), BridgeError> {
        for (plane, identity) in
            std::iter::once((ExecutionPlane::OfficialCodex, &self.manifest.official)).chain(
                self.manifest
                    .enhanced
                    .as_ref()
                    .map(|identity| (ExecutionPlane::EnhancedCodex, identity)),
            )
        {
            if !identity.executable.is_absolute() || !identity.executable.is_file() {
                return Err(BridgeError::ExecutableUnavailable {
                    plane,
                    path: identity.executable.clone(),
                });
            }
            std::fs::create_dir_all(&identity.codex_home)?;
        }
        if let Some(parent) = self.manifest.binding_db.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Ok(())
    }
}

pub fn run_from_env() -> Result<(), BridgeError> {
    startup_mark("start");
    super::child_reaper::bind_children_to_this_process();
    let child_args = env::args().skip(1).collect::<Vec<_>>();
    let manifest_path = LaunchManifestV1::default_path();
    super::artifact_digests::remember_in(
        manifest_path.with_file_name(super::artifact_digests::ARTIFACT_DIGESTS_FILE),
    );
    if !child_args.iter().any(|arg| arg == "app-server") {
        return delegate_non_app_server(&manifest_path, child_args);
    }
    let parent_executable =
        super::process_info::own_parent_pid().and_then(super::process_info::executable_of);
    if is_startup_config_read(&child_args) {
        return delegate_startup_config_read(
            &manifest_path,
            parent_executable.as_deref(),
            &child_args,
        );
    }
    if is_native_tool_helper(parent_executable.as_deref()) {
        let manifest = LaunchManifestV1::read(&manifest_path)?;
        let (official, _) = super::official_drift::resolve_official(&manifest)?;
        return wait_for_delegated_command(native_tool_app_server_command(&official, &child_args));
    }
    if bridge_is_started_by_codex_desktop() {
        let mut manifest = LaunchManifestV1::read(&manifest_path)?;
        let shipped = parent_executable
            .as_deref()
            .and_then(super::official_drift::desktop_shipped_core);
        super::launch_manifest::prime_digests(
            shipped
                .as_deref()
                .into_iter()
                .chain(manifest.verified_artifacts()),
        );
        startup_mark("digests primed");
        let (official, source) = super::official_drift::resolve_official_for_desktop(
            &manifest,
            parent_executable.as_deref(),
        )?;
        startup_mark("official resolved");
        manifest.official_helpers =
            super::official_drift::expected_helpers(&manifest, &official.artifact_sha256);
        // Desktop replaced its core with one this launch never checked, or
        // Vellum gave the lease back. Serving plain Official keeps Desktop
        // usable until Vellum rebuilds the launch; exiting here is what left it
        // with no app-server at all.
        let fallback = match source {
            OfficialSource::Drifted => Some("officialDrift"),
            _ if enhanced_lease_released() => Some("leaseReleased"),
            _ => None,
        };
        if let Some(reason) = fallback {
            return run_fallback(manifest, official, child_args, reason);
        }
        // A successor was checked against this launch before Desktop moved to
        // it, so it gets the same Enhanced plane the pinned core would have.
        manifest.official = official;
        return run(BridgeConfig::from_manifest(manifest, child_args)?);
    }
    run(BridgeConfig::load(&manifest_path, child_args)?)
}

/// Plain Official for Desktop, still through the bridge. The delegated command
/// this replaced inherited Desktop's stdio outright, which left Vellum blind to
/// the turns running on it: it could neither tell when replacing it was safe
/// nor see that it was there at all. Routed through the bridge with no
/// Enhanced core and no relay, every thread goes to Official exactly as before
/// and the attestation keeps an honest count.
fn run_fallback(
    manifest: LaunchManifestV1,
    official: RuntimeBinaryIdentity,
    child_args: Vec<String>,
    reason: &'static str,
) -> Result<(), BridgeError> {
    let config = TrustedModelProviderMap::read(&manifest.model_provider_map_path)
        .map_err(BridgeError::from)
        .and_then(|model_provider_map| {
            let config = BridgeConfig {
                manifest: LaunchManifestV1 {
                    official: official.clone(),
                    enhanced: None,
                    relay: None,
                    ..manifest
                },
                model_provider_map,
                child_args: child_args.clone(),
            };
            config.validate()?;
            Ok(config)
        });
    match config {
        Ok(config) => run_with(config, Some(reason)),
        // Without a usable provider map or binding store there is nothing to
        // track turns with; plain Official is still better than no app-server.
        Err(_) => wait_for_delegated_command(released_app_server_command(&official, &child_args)),
    }
}

/// True once Vellum has given `CODEX_CLI_PATH` back (it exited, or Enhanced
/// was disabled). A Codex Desktop started while the lease was held keeps the
/// bridge path in its own environment and respawns it whenever its App Server
/// dies, including after Vellum stops the bridge on exit. Without this check
/// that respawn would bring the Enhanced core straight back.
fn enhanced_lease_released() -> bool {
    #[cfg(target_os = "windows")]
    {
        match super::env_lease::read_user_environment(super::env_lease::CODEX_CLI_PATH) {
            Ok(Some(value)) => !super::env_lease::names_vellum_bridge(&value),
            Ok(None) => true,
            // Unreadable is not evidence of release; keep serving Enhanced.
            Err(_) => false,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Plain Official App Server for a Desktop whose Enhanced lease is gone. It
/// stays the Desktop's App Server (remote control untouched), it just has no
/// Enhanced plane, relay, or attestation.
fn released_app_server_command(official: &RuntimeBinaryIdentity, args: &[String]) -> Command {
    let mut command = Command::new(&official.executable);
    command
        .args(args)
        .env("CODEX_HOME", &official.codex_home)
        .env_remove("CODEX_CLI_PATH");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn is_native_tool_helper(parent: Option<&Path>) -> bool {
    let name = parent
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "codex-computer-use.exe"
            | "codex-computer-use-arm64.exe"
            | "codex-computer-use"
            // Browser Use reads configRequirements/read and config/read through
            // an App Server spawned by the native Node REPL runtime. It shares
            // CODEX_CLI_PATH but is not another Desktop relay owner.
            | "node_repl.exe"
            | "node_repl"
    )
}

fn native_tool_app_server_command(official: &RuntimeBinaryIdentity, args: &[String]) -> Command {
    // Native tool helpers use CODEX_CLI_PATH for auth and policy reads. They are
    // not Desktop execution clients and must not acquire the relay owner lock
    // or write Desktop attestations. Keep its native protocol and shared home.
    let mut command = Command::new(&official.executable);
    command
        .args(args)
        .env("CODEX_HOME", &official.codex_home)
        .env(REMOTE_CONTROL_DISABLED_ENV, "1")
        .env_remove("CODEX_CLI_PATH");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

/// Codex Desktop also runs `CODEX_CLI_PATH` for one-shot commands. Those are
/// unmodified Official Codex behavior and must stay that way.
fn delegate_non_app_server(manifest_path: &Path, args: Vec<String>) -> Result<(), BridgeError> {
    let manifest = LaunchManifestV1::read(manifest_path)?;
    let official = super::official_drift::resolve_official(&manifest)
        .map(|(official, _)| official.executable)
        .unwrap_or(manifest.official.executable);
    let mut command = Command::new(official);
    command.args(args);
    wait_for_delegated_command(command)
}

/// Codex Desktop 26.1021 reads its startup policy before any window opens by
/// running `app-server --print-startup-config ...` once and parsing the JSON
/// the core prints. Despite the `app-server` token this is a one-shot command,
/// not an App Server session: bridged, it printed nothing Desktop could parse,
/// and on 2026-10-24 Desktop stopped at "Organization settings could not be
/// loaded" with Retry asking the same bridge again.
fn is_startup_config_read(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--print-startup-config")
}

/// Only a core as new as the Desktop asking knows the startup flags; the
/// launch pin and the Enhanced core may predate them. The read goes to the
/// core Desktop ships, as it would without Vellum, run from a copy where this
/// machine does not let the bridge execute it in place, and to the resolved
/// Official core only where neither is possible.
fn delegate_startup_config_read(
    manifest_path: &Path,
    parent: Option<&Path>,
    args: &[String],
) -> Result<(), BridgeError> {
    let manifest = LaunchManifestV1::read(manifest_path)?;
    let shipped = parent
        .filter(|parent| super::desktop_manager::is_known_codex_desktop_executable(parent))
        .and_then(super::official_drift::desktop_shipped_core)
        .and_then(|shipped| super::official_drift::runnable_shipped_core(&manifest, &shipped, &[]));
    let executable = match shipped {
        Some(shipped) => shipped,
        None => super::official_drift::resolve_official(&manifest)
            .map(|(official, _)| official.executable)
            .unwrap_or_else(|_| manifest.official.executable.clone()),
    };
    wait_for_delegated_command(startup_config_command(
        &executable,
        &manifest.official.codex_home,
        args,
    ))
}

fn startup_config_command(executable: &Path, codex_home: &Path, args: &[String]) -> Command {
    let mut command = Command::new(executable);
    command
        .args(args)
        .env("CODEX_HOME", codex_home)
        .env_remove("CODEX_CLI_PATH");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}

fn wait_for_delegated_command(mut command: Command) -> Result<(), BridgeError> {
    super::child_reaper::own_process_group(&mut command);
    let mut child = command.spawn()?;
    let _group = super::child_reaper::ProcessGroupGuard::adopt(child.id());
    let status = child.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(BridgeError::DelegatedCommandFailed(status.code()))
    }
}

pub fn run(config: BridgeConfig) -> Result<(), BridgeError> {
    config.validate()?;
    if config.manifest.relay.is_some() {
        return multiplex::run(config);
    }
    run_with(config, None)
}

fn run_with(config: BridgeConfig, fallback: Option<&str>) -> Result<(), BridgeError> {
    let manifest = config.manifest.clone();
    let adopted_by_desktop = bridge_is_started_by_codex_desktop();
    let state_paths = bridge_state_paths(&manifest.attestation_path, adopted_by_desktop)?;
    let mut attestation = AttestationWriter::new(
        state_paths.attestation.clone(),
        manifest.launch_id.clone(),
        manifest.model_provider_map_sha256.clone(),
        manifest.binding_db.clone(),
        ChildAttestation {
            binary_sha256: manifest.official.artifact_sha256.clone(),
            runtime_digest: manifest.official.runtime_digest.clone(),
            ..ChildAttestation::default()
        },
        enhanced_child_attestation(&manifest),
    );
    attestation.set_incomplete_official(super::launch_manifest::missing_official_helpers(
        &manifest.official.executable,
        &manifest.official_helpers,
    ));
    if let Some(reason) = fallback {
        attestation.set_fallback(reason);
    }
    let _ = attestation.flush();

    let store = match ThreadRuntimeBindingStore::open(&manifest.binding_db) {
        Ok(store) => store,
        Err(error) => return Err(fail_attestation(&mut attestation, error.into())),
    };
    let bindings = match store.list() {
        Ok(bindings) => bindings,
        Err(error) => return Err(fail_attestation(&mut attestation, error.into())),
    };
    let providers = manifest.providers();
    let (events_tx, events_rx) = mpsc::channel();
    let mut official = match ChildProcess::spawn(
        ExecutionPlane::OfficialCodex,
        &manifest,
        &config.child_args,
        events_tx.clone(),
        adopted_by_desktop,
    ) {
        Ok(child) => child,
        Err(error) => return Err(fail_attestation(&mut attestation, error)),
    };
    attestation.set_child_pid(ExecutionPlane::OfficialCodex, official.pid());
    let mut enhanced = if manifest.enhanced.is_some() {
        Some(
            match ChildProcess::spawn(
                ExecutionPlane::EnhancedCodex,
                &manifest,
                &config.child_args,
                events_tx.clone(),
                adopted_by_desktop,
            ) {
                Ok(child) => child,
                Err(error) => {
                    official.terminate();
                    return Err(fail_attestation(&mut attestation, error));
                }
            },
        )
    } else {
        None
    };
    if let Some(enhanced) = enhanced.as_ref() {
        attestation.set_child_pid(ExecutionPlane::EnhancedCodex, enhanced.pid());
    }
    let _ = attestation.flush();
    spawn_client_reader(events_tx);

    let stdout = std::io::stdout();
    let mut client_out = BufWriter::new(stdout.lock());
    let mut state = BridgeState::for_launch(
        &manifest,
        store,
        providers,
        config.model_provider_map,
        attestation,
    );
    state.backend_relay = desktop_backend_relay(&manifest, adopted_by_desktop);
    // Desktop builds currently ship without the optional relay sidecar, so
    // this is the production bridge path. Keep the same launch-scoped
    // observation file the relay path writes; otherwise the Enhanced Core tab
    // can report "no observations" while this bridge is actively serving.
    let observation_path = state_paths.observations.clone();
    let mut observations = RuntimeObservations::new(manifest.launch_id.clone());
    observations.seed_bindings(&bindings);
    let _ = observations.write(&observation_path);

    loop {
        let event = match events_rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(event) => event,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = observations.write(&observation_path);
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let outcome = match event {
            BridgeEvent::Client(line) => match state.on_client_line(&line) {
                Ok(actions) => Ok(actions),
                Err(error) => Ok(vec![BridgeAction::ToClient(client_error(&line, &error))]),
            },
            BridgeEvent::Child(plane, line) => {
                if let Ok(value) = serde_json::from_str::<Value>(&line) {
                    observations.observe(plane.as_str(), &value);
                }
                state.on_child_line(plane, &line)
            }
            BridgeEvent::ClientClosed => break,
            BridgeEvent::ChildClosed(plane) => {
                state.mark_child_exited(plane, "app-server exited");
                let message = json!({
                    "method": "vellum/runtimeFailed",
                    "params": {"plane": plane.as_str(), "message": "app-server exited"}
                });
                write_json(&mut client_out, &message)?;
                continue;
            }
            BridgeEvent::ReadFailed(origin, message) => {
                state
                    .attestation
                    .mark_failed(format!("{origin}: {message}"));
                let _ = state.attestation.flush();
                return Err(BridgeError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("{origin}: {message}"),
                )));
            }
        };
        match outcome {
            Ok(actions) => {
                for action in actions {
                    match action {
                        BridgeAction::ToChild(plane, value) => {
                            // Requests such as thread/read and thread/resume
                            // are already real observations before the child
                            // emits a notification. Recording both directions
                            // also keeps idle sessions visible.
                            observations.observe(plane.as_str(), &value);
                            match plane {
                                ExecutionPlane::OfficialCodex => official.send(&value)?,
                                ExecutionPlane::EnhancedCodex => enhanced
                                    .as_mut()
                                    .ok_or_else(|| {
                                        BridgeError::Protocol("Enhanced core is unavailable".into())
                                    })?
                                    .send(&value)?,
                            }
                        }
                        BridgeAction::ToClient(value) => write_json(&mut client_out, &value)?,
                        // No transport sidecar is packaged in this build, so
                        // one child must own the relay. Use Official because it
                        // owns Desktop's native conversations and their active
                        // writers. The shared CODEX_HOME makes those threads
                        // visible from Enhanced, but does not transfer their
                        // in-memory writer or subscriptions.
                        BridgeAction::ToRelay(value) => match FALLBACK_REMOTE_CONTROL_PLANE {
                            ExecutionPlane::OfficialCodex => official.send(&value)?,
                            ExecutionPlane::EnhancedCodex => enhanced
                                .as_mut()
                                .ok_or_else(|| {
                                    BridgeError::Protocol("Enhanced core is unavailable".into())
                                })?
                                .send(&value)?,
                        },
                    }
                }
            }
            Err(error) => {
                write_json(
                    &mut client_out,
                    &json!({
                        "method": "vellum/runtimeError",
                        "params": {"message": error.to_string()}
                    }),
                )?;
            }
        }
        let _ = observations.write(&observation_path);
    }
    official.terminate();
    if let Some(enhanced) = enhanced.as_mut() {
        enhanced.terminate();
    }
    state.attestation.mark_stopped();
    let _ = state.attestation.flush();
    let _ = observations.write(&observation_path);
    Ok(())
}

fn fail_attestation(attestation: &mut AttestationWriter, error: BridgeError) -> BridgeError {
    attestation.mark_failed(error.to_string());
    let _ = attestation.flush();
    error
}

fn enhanced_child_attestation(manifest: &LaunchManifestV1) -> ChildAttestation {
    manifest
        .enhanced
        .as_ref()
        .map(|identity| ChildAttestation {
            binary_sha256: identity.artifact_sha256.clone(),
            runtime_digest: identity.runtime_digest.clone(),
            ..ChildAttestation::default()
        })
        .unwrap_or_else(|| ChildAttestation {
            exited: true,
            ..ChildAttestation::default()
        })
}

fn write_json(writer: &mut impl Write, value: &Value) -> Result<(), BridgeError> {
    serde_json::to_writer(&mut *writer, value)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

struct ChildProcess {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    _group: super::child_reaper::ProcessGroupGuard,
}

impl ChildProcess {
    fn spawn(
        plane: ExecutionPlane,
        manifest: &LaunchManifestV1,
        args: &[String],
        events: mpsc::Sender<BridgeEvent>,
        adopted_by_desktop: bool,
    ) -> Result<Self, BridgeError> {
        let identity = match plane {
            ExecutionPlane::OfficialCodex => &manifest.official,
            ExecutionPlane::EnhancedCodex => manifest
                .enhanced
                .as_ref()
                .ok_or_else(|| BridgeError::Protocol("Enhanced core is unavailable".into()))?,
        };
        let mut command = Command::new(&identity.executable);
        command
            .args(child_model_provider_args(plane, &identity.codex_home))
            .args(args)
            // A child that inherited either of these would re-enter the bridge
            // and fork-bomb the machine.
            .env_remove("CODEX_CLI_PATH")
            .env_remove(super::launch_manifest::LAUNCH_MANIFEST_ENV)
            // Never let a value inherited from the bridge enable hooks in the
            // Official child. Enhanced receives both values explicitly below.
            .env_remove(FEATURE_PROFILE_ENV)
            .env_remove(ABLATION_PROFILE_ENV)
            .env_remove(ENHANCED_COMMIT_ENV)
            .env_remove(ENHANCED_DEBUG_LOG_ENV)
            .env("CODEX_HOME", &identity.codex_home)
            .env(PLANE_ENV, plane.as_str())
            .env(DIGEST_ENV, &identity.runtime_digest)
            .env(LAUNCH_ID_ENV, &manifest.launch_id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        // Both cores share one installation id, and the Remote Control service
        // accepts exactly one online app server for it. Without the optional
        // multi-client relay, allowing both children to connect creates a
        // startup race: whichever child wins can only serve threads owned by
        // that plane, while the other retries forever with HTTP 409. Keep the
        // documented fallback owner deterministic.
        configure_fallback_remote_control(&mut command, plane, adopted_by_desktop);
        if plane == ExecutionPlane::EnhancedCodex {
            let features: EnhancedRuntimeFeatures = manifest.feature_profile.clone().into();
            command
                .env(ENHANCED_COMMIT_ENV, &manifest.enhanced_commit)
                .env(
                    ENHANCED_DEBUG_LOG_ENV,
                    identity
                        .codex_home
                        .join("log")
                        .join("enhanced-events.jsonl"),
                )
                .env(
                    FEATURE_PROFILE_ENV,
                    serde_json::to_string(&manifest.feature_profile).unwrap_or_default(),
                );
            if let Some(profile) = ablation_profile_label(features) {
                command.env(ABLATION_PROFILE_ENV, profile);
            }
        }
        super::child_reaper::own_process_group(&mut command);
        let mut child = command.spawn().map_err(|source| BridgeError::Spawn {
            plane,
            path: identity.executable.clone(),
            source,
        })?;
        let group = super::child_reaper::ProcessGroupGuard::adopt(child.id());
        let stdin = child.stdin.take().ok_or(BridgeError::MissingPipe(plane))?;
        let stdout = child.stdout.take().ok_or(BridgeError::MissingPipe(plane))?;
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(line) => {
                        if events.send(BridgeEvent::Child(plane, line)).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = events.send(BridgeEvent::ReadFailed(
                            plane.as_str().into(),
                            error.to_string(),
                        ));
                        return;
                    }
                }
            }
            let _ = events.send(BridgeEvent::ChildClosed(plane));
        });
        Ok(Self {
            child,
            stdin: BufWriter::new(stdin),
            _group: group,
        })
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn send(&mut self, value: &Value) -> Result<(), BridgeError> {
        write_json(&mut self.stdin, value)
    }

    fn terminate(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An error that returns out of `run` must not leave the core running: a
/// dropped `std::process::Child` is detached, not killed.
impl Drop for ChildProcess {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.terminate();
        }
    }
}

fn ablation_profile_label(features: EnhancedRuntimeFeatures) -> Option<&'static str> {
    [
        AblationProfile::E0,
        AblationProfile::E1,
        AblationProfile::E2,
        AblationProfile::E3,
        AblationProfile::E4,
        AblationProfile::E5,
    ]
    .into_iter()
    .find(|profile| profile.features() == features)
    .map(AblationProfile::as_str)
}

fn spawn_client_reader(events: mpsc::Sender<BridgeEvent>) {
    thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(line) => {
                    if events.send(BridgeEvent::Client(line)).is_err() {
                        return;
                    }
                }
                Err(error) => {
                    let _ =
                        events.send(BridgeEvent::ReadFailed("desktop".into(), error.to_string()));
                    return;
                }
            }
        }
        let _ = events.send(BridgeEvent::ClientClosed);
    });
}

enum BridgeEvent {
    Client(String),
    Child(ExecutionPlane, String),
    ClientClosed,
    ChildClosed(ExecutionPlane),
    ReadFailed(String, String),
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::enum_variant_names)]
enum BridgeAction {
    ToChild(ExecutionPlane, Value),
    ToRelay(Value),
    ToClient(Value),
}

#[derive(Debug, Clone)]
struct PendingBinding {
    plane: ExecutionPlane,
    provider_id: String,
    model_id: String,
    expected_thread_id: Option<String>,
}

struct BridgeState {
    store: ThreadRuntimeBindingStore,
    providers: TrustedProviderSet,
    official_digest: String,
    enhanced_digest: String,
    model_provider_map: TrustedModelProviderMap,
    /// The manifest this launch was read from, re-read when a request names a
    /// model the map does not know (see `follow_model_provider_map`).
    launch_manifest_path: Option<PathBuf>,
    launch_id: String,
    model_provider_map_sha256: String,
    pending_bindings: HashMap<String, PendingBinding>,
    /// Threads whose turn the bridge has seen begin and not seen end, with the
    /// plane serving them so a child that dies takes only its own turns down.
    open_turns: HashMap<String, ExecutionPlane>,
    /// Turn requests still awaiting a response, and how each one ends.
    turn_requests: HashMap<String, TurnRequest>,
    shadow_requests: HashSet<String>,
    initialize_requests: HashSet<String>,
    /// `account/read` requests still awaiting Official's answer.
    account_reads: HashSet<String>,
    /// Where Vellum advertises Desktop's backend relay, if this bridge may
    /// point Desktop at it (see `backend_relay`).
    backend_relay: Option<PathBuf>,
    /// Translated id -> (plane, the child's own id, method).
    server_requests: HashMap<String, (ExecutionPlane, Value, String)>,
    next_server_request: u64,
    /// Official `thread/resume` requests that named `vellum-official`, by
    /// request id, kept in case Official refuses the switch (see
    /// `refuses_switch_from_builtin_openai`).
    official_resume_retries: HashMap<String, OfficialResumeRetry>,
    /// The CODEX_HOME the Official child serves, whose state database records
    /// each thread's saved provider.
    official_codex_home: Option<PathBuf>,
    /// Official `thread/resume` and `thread/fork` requests awaiting an answer.
    official_thread_loads: HashSet<String>,
    /// Threads Official loaded on the built-in `openai` table, and the
    /// children they spawned.
    builtin_openai_threads: HashSet<String>,
    official_exited: bool,
    enhanced_exited: bool,
    attestation: AttestationWriter,
    journal: QualificationJournal,
}

/// An Official resume that named `vellum-official`, in the forms the bridge
/// may resend it in.
struct OfficialResumeRetry {
    thread_id: String,
    /// The request as sent, resent once the thread's saved provider has been
    /// moved; `None` after that resend.
    named: Option<Value>,
    /// The same request without a provider: the thread resumes on the table
    /// it was saved under.
    unnamed: Value,
}

/// A turn request the client sent and the child has not answered.
struct TurnRequest {
    thread_id: String,
    /// `turn/create` carries the whole turn and is finished when it answers.
    /// `turn/start` only acknowledges; that turn ends on `turn/completed`.
    closes_on_response: bool,
}

impl BridgeState {
    #[allow(clippy::too_many_arguments)]
    fn new(
        store: ThreadRuntimeBindingStore,
        providers: TrustedProviderSet,
        official_digest: String,
        enhanced_digest: String,
        model_provider_map: TrustedModelProviderMap,
        attestation: AttestationWriter,
        journal: QualificationJournal,
    ) -> Self {
        Self {
            store,
            providers,
            official_digest,
            enhanced_digest,
            model_provider_map,
            launch_manifest_path: None,
            launch_id: String::new(),
            model_provider_map_sha256: String::new(),
            pending_bindings: HashMap::new(),
            open_turns: HashMap::new(),
            turn_requests: HashMap::new(),
            shadow_requests: HashSet::new(),
            initialize_requests: HashSet::new(),
            account_reads: HashSet::new(),
            backend_relay: None,
            server_requests: HashMap::new(),
            next_server_request: 1,
            official_resume_retries: HashMap::new(),
            official_codex_home: None,
            official_thread_loads: HashSet::new(),
            builtin_openai_threads: HashSet::new(),
            official_exited: false,
            enhanced_exited: false,
            attestation,
            journal,
        }
    }

    /// The state a launch's bridge serves with, on either transport.
    fn for_launch(
        manifest: &LaunchManifestV1,
        store: ThreadRuntimeBindingStore,
        providers: TrustedProviderSet,
        model_provider_map: TrustedModelProviderMap,
        attestation: AttestationWriter,
    ) -> Self {
        let mut state = Self::new(
            store,
            providers,
            manifest.official.runtime_digest.clone(),
            manifest.enhanced_digest(),
            model_provider_map,
            attestation,
            QualificationJournal::new(
                manifest.qualification_journal_path.clone(),
                manifest.launch_id.clone(),
            ),
        );
        state.official_codex_home = Some(manifest.official.codex_home.clone());
        state.launch_manifest_path =
            env::var_os(super::launch_manifest::LAUNCH_MANIFEST_ENV).map(PathBuf::from);
        state.launch_id = manifest.launch_id.clone();
        state.model_provider_map_sha256 = manifest.model_provider_map_sha256.clone();
        state
    }

    /// Picks up models enabled in Vellum after this bridge started.
    ///
    /// Desktop re-reads the model catalog as soon as Vellum writes it, so a
    /// model ticked a minute ago is already in its picker. This bridge read
    /// the map once at startup, though, and refused every `thread/start` for
    /// that model with "requires a mapped model or trusted modelProvider"
    /// until Desktop was restarted. Vellum now rewrites the map and its
    /// digest in the same launch (`refresh_model_provider_map`), and this
    /// takes the new map only when it is still this launch and the file on
    /// disk is exactly the one the manifest names.
    fn follow_model_provider_map(&mut self, params: &Value) {
        let Some(model_id) = params
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| !model.trim().is_empty())
        else {
            return;
        };
        if self.model_provider_map.resolve(model_id).is_some() {
            return;
        }
        let Some(manifest_path) = self.launch_manifest_path.as_deref() else {
            return;
        };
        let Ok(manifest) = LaunchManifestV1::read(manifest_path) else {
            return;
        };
        if manifest.launch_id != self.launch_id
            || manifest.model_provider_map_sha256 == self.model_provider_map_sha256
        {
            return;
        }
        let digest_matches = super::launch_manifest::sha256_file(&manifest.model_provider_map_path)
            .is_ok_and(|actual| actual == manifest.model_provider_map_sha256);
        if !digest_matches {
            return;
        }
        let Ok(map) = TrustedModelProviderMap::read(&manifest.model_provider_map_path) else {
            return;
        };
        log::info!(
            "[Enhanced] launch {} picked up model provider map {} for {model_id}",
            self.launch_id,
            manifest.model_provider_map_sha256
        );
        self.model_provider_map = map;
        self.model_provider_map_sha256 = manifest.model_provider_map_sha256;
    }

    fn mark_child_exited(&mut self, plane: ExecutionPlane, reason: &str) {
        // Whatever that child was in the middle of is not in flight any more.
        // Leaving the count up would refuse every restart from here on.
        self.open_turns.retain(|_, serving| *serving != plane);
        self.publish_open_turns();

        match plane {
            ExecutionPlane::OfficialCodex => self.official_exited = true,
            ExecutionPlane::EnhancedCodex => self.enhanced_exited = true,
        }
        self.attestation.mark_exited(plane);
        self.attestation
            .set_failure_reason(format!("{}: {reason}", plane.as_str()));
        let _ = self.attestation.flush();
    }

    /// A dead child never gets traffic silently rerouted to the other plane —
    /// that reroute is precisely the false success this gate exists to stop.
    fn ensure_plane_available(&self, plane: ExecutionPlane) -> Result<(), BridgeError> {
        let exited = match plane {
            ExecutionPlane::OfficialCodex => self.official_exited,
            ExecutionPlane::EnhancedCodex => self.enhanced_exited,
        };
        if exited {
            return Err(BridgeError::RuntimeUnavailable { plane });
        }
        Ok(())
    }

    /// Codex Desktop asked for a turn.
    ///
    /// Vellum decides whether a restart is safe by reading the attestation, and
    /// until this existed the answer came from a counter that only sees Proxy
    /// traffic. An Official-plane turn never touches that counter, so "idle"
    /// was true of Vellum and false of Codex, and a restart on that answer
    /// destroyed a thread that had not been written to disk yet.
    fn open_turn(
        &mut self,
        method: &str,
        params: &Value,
        plane: ExecutionPlane,
        id: Option<&Value>,
    ) {
        let closes_on_response = match method {
            "turn/create" => true,
            "turn/start" => false,
            _ => return,
        };
        let Some(thread_id) = find_thread_id(params).map(str::to_string) else {
            return;
        };
        if let Some(id) = id {
            self.turn_requests.insert(
                id_key(id),
                TurnRequest {
                    thread_id: thread_id.clone(),
                    closes_on_response,
                },
            );
        }
        self.open_turns.insert(thread_id, plane);
        self.publish_open_turns();
    }

    fn close_turn(&mut self, thread_id: &str) {
        if self.open_turns.remove(thread_id).is_some() {
            self.publish_open_turns();
        }
    }

    fn publish_open_turns(&mut self) {
        let open = self.open_turns.len() as u32;
        self.attestation.set_open_turns(open);
    }

    fn on_client_line(&mut self, line: &str) -> Result<Vec<BridgeAction>, BridgeError> {
        let mut value: Value = serde_json::from_str(line)?;
        if value.get("method").is_none() {
            return self.route_client_response(value);
        }
        let method = value["method"].as_str().unwrap_or_default();
        if super::contracts::is_remote_control(method) {
            return Ok(vec![BridgeAction::ToRelay(value)]);
        }
        if method == "initialized" {
            if self.enhanced_digest.is_empty() {
                return Ok(vec![BridgeAction::ToChild(
                    ExecutionPlane::OfficialCodex,
                    value,
                )]);
            }
            return Ok(vec![
                BridgeAction::ToChild(ExecutionPlane::OfficialCodex, value.clone()),
                BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, value),
            ]);
        }
        // Desktop uses this global Official-account snapshot to disable the
        // composer, even for threads routed to a third-party provider. Keep
        // the actual quota in Vellum and let each attempted turn reach its
        // provider, which can still return a real quota error.
        if method == "account/rateLimits/read" {
            let id = value
                .get("id")
                .cloned()
                .ok_or_else(|| BridgeError::Protocol("rate limits request has no id".into()))?;
            return Ok(vec![BridgeAction::ToClient(json!({
                "id": id,
                "result": {"rateLimits": {}}
            }))]);
        }
        if method == "initialize" {
            let Some(id) = value.get("id").cloned() else {
                return Err(BridgeError::Protocol("initialize request has no id".into()));
            };
            self.initialize_requests.insert(id_key(&id));
            if self.enhanced_digest.is_empty() {
                return Ok(vec![BridgeAction::ToChild(
                    ExecutionPlane::OfficialCodex,
                    value,
                )]);
            }
            let translated = format!("vellum:shadow:initialize:{}", self.next_server_request);
            self.next_server_request += 1;
            self.shadow_requests
                .insert(id_key(&Value::String(translated.clone())));
            let mut shadow = value.clone();
            shadow["id"] = Value::String(translated);
            return Ok(vec![
                BridgeAction::ToChild(ExecutionPlane::OfficialCodex, value),
                BridgeAction::ToChild(ExecutionPlane::EnhancedCodex, shadow),
            ]);
        }
        let id = value.get("id").cloned();
        if method == "account/read" {
            if let Some(id) = id.as_ref() {
                self.account_reads.insert(id_key(id));
            }
        }
        let params = value.get("params").unwrap_or(&Value::Null);
        self.follow_model_provider_map(params);
        let (plane, pending, child_provider_id) = self.route_method(method, params)?;
        self.ensure_plane_available(plane)?;
        self.open_turn(method, params, plane, id.as_ref());
        let loads_official_thread = plane == ExecutionPlane::OfficialCodex
            && matches!(method, "thread/resume" | "thread/fork");
        let resumed_on_vellum_official = (method == "thread/resume"
            && child_provider_id.as_deref() == Some(crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME))
        .then(|| params.get("threadId").and_then(Value::as_str))
        .flatten()
        .map(str::to_string);
        if let Some(child_provider_id) = child_provider_id {
            value["params"]["modelProvider"] = Value::String(child_provider_id);
        }
        normalize_enhanced_guardian_config(plane, &mut value);
        list_threads_of_both_vellum_providers(&mut value);
        if let (Some(id), true) = (id.as_ref(), loads_official_thread) {
            self.official_thread_loads.insert(id_key(id));
            if let Some(thread_id) = resumed_on_vellum_official {
                let mut unnamed = value.clone();
                if let Some(params) = unnamed.get_mut("params").and_then(Value::as_object_mut) {
                    params.remove("modelProvider");
                }
                self.official_resume_retries.insert(
                    id_key(id),
                    OfficialResumeRetry {
                        thread_id,
                        named: Some(value.clone()),
                        unnamed,
                    },
                );
            }
        }
        if let (Some(id), Some(pending)) = (id.as_ref(), pending) {
            self.pending_bindings.insert(id_key(id), pending);
        }
        Ok(vec![BridgeAction::ToChild(plane, value)])
    }

    /// A thread saved on a third-party table that this bridge never bound --
    /// one started by the Codex CLI, or by anything other than Desktop --
    /// reaches the bridge as a bare `thread/resume` with neither a model nor a
    /// provider. That is the shape of a pre-Vellum Official thread, so it was
    /// sent to Official on `vellum-official`, and Codex refused: "Cannot change
    /// this thread's model provider from `vellum` to `vellum-official`".
    /// Desktop showed 無法繼續對話 and the thread could never be opened.
    ///
    /// The refusal names the table the thread is saved on. The model saved
    /// with it is read from Codex's state database (read-only), and the request
    /// is routed again exactly as if Desktop had named that model, so the
    /// trusted map, the plane and every provider check apply unchanged. It is
    /// resent only when that route serves the very table the thread is saved
    /// on; otherwise the refusal goes back to Desktop as before.
    fn resume_on_saved_third_party_route(
        &mut self,
        key: &str,
        retry: &OfficialResumeRetry,
        response: &Value,
    ) -> Result<Option<BridgeAction>, BridgeError> {
        let Some(saved_provider) = refused_switch_from(response) else {
            return Ok(None);
        };
        if saved_provider == BUILTIN_OPENAI_PROVIDER
            || saved_provider == crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME
        {
            return Ok(None);
        }
        let Some(codex_home) = self.official_codex_home.clone() else {
            return Ok(None);
        };
        let saved_model = match saved_thread_model(&codex_home, &retry.thread_id, &saved_provider) {
            Ok(model) => model,
            Err(reason) => {
                self.journal.record_rejected(
                    "thread/resume",
                    format!(
                        "thread {} saved on {saved_provider}: {reason}",
                        retry.thread_id
                    ),
                );
                return Ok(None);
            }
        };
        let mut request = retry.unnamed.clone();
        request["params"]["model"] = Value::String(saved_model.clone());
        let params = request["params"].clone();
        self.follow_model_provider_map(&params);
        let (plane, pending, child_provider_id) = match self.route_method("thread/resume", &params)
        {
            Ok((plane, Some(pending), Some(child))) if child == saved_provider => {
                (plane, pending, child)
            }
            _ => {
                self.journal.record_rejected(
                    "thread/resume",
                    format!(
                        "thread {} saved on {saved_provider} with model {saved_model}: no route serves that table",
                        retry.thread_id
                    ),
                );
                return Ok(None);
            }
        };
        self.ensure_plane_available(plane)?;
        request["params"]["modelProvider"] = Value::String(child_provider_id);
        normalize_enhanced_guardian_config(plane, &mut request);
        if plane != ExecutionPlane::OfficialCodex {
            self.official_thread_loads.remove(key);
        }
        self.pending_bindings.insert(key.to_string(), pending);
        self.journal.record_rejected(
            "thread/resume",
            format!(
                "unbound thread {} saved on {saved_provider}: resent on the route for {saved_model}",
                retry.thread_id
            ),
        );
        Ok(Some(BridgeAction::ToChild(plane, request)))
    }

    fn route_client_response(
        &mut self,
        mut value: Value,
    ) -> Result<Vec<BridgeAction>, BridgeError> {
        let Some(id) = value.get("id") else {
            return Err(BridgeError::Protocol("response without id".into()));
        };
        let key = id_key(id);
        let Some((plane, original_id, method)) = self.server_requests.remove(&key) else {
            return Err(BridgeError::Protocol(format!(
                "unknown server request response id {key}"
            )));
        };
        self.ensure_plane_available(plane)?;
        value["id"] = original_id;
        if plane == ExecutionPlane::EnhancedCodex && method == "item/tool/call" {
            if let Some(result) = value.get_mut("result") {
                super::contracts::legacy_dynamic_tool_reply(result);
            }
        }
        Ok(vec![BridgeAction::ToChild(plane, value)])
    }

    fn route_method(
        &self,
        method: &str,
        params: &Value,
    ) -> Result<(ExecutionPlane, Option<PendingBinding>, Option<String>), BridgeError> {
        // Every frontend uses the same immutable task binding. Relay management
        // is intercepted before this execution-plane router.
        match method {
            "thread/start" => {
                let (pending, child_provider_id) =
                    self.pending_from_provider(params, None, false)?;
                Ok((pending.plane, Some(pending), Some(child_provider_id)))
            }
            "thread/resume" => {
                let thread_id = required_string(params, "threadId")?;
                if let Some(binding) = self.store.get(thread_id)? {
                    let binding = self.effective_binding(binding);
                    let child_provider_id =
                        self.ensure_provider_does_not_switch(params, &binding)?;
                    return Ok((binding.plane, None, child_provider_id));
                }
                let (pending, child_provider_id) =
                    self.pending_from_provider(params, Some(thread_id.into()), true)?;
                Ok((pending.plane, Some(pending), Some(child_provider_id)))
            }
            "thread/fork" => {
                let thread_id = required_string(params, "threadId")?;
                let binding = self.require_binding(thread_id)?;
                let child_provider_id = match self.ensure_provider_does_not_switch(params, &binding)
                {
                    Ok(child_provider_id) => child_provider_id,
                    // A fork is the new thread the guard asks for. Desktop
                    // lets a thread change model mid-way -- an Official
                    // thread continued on a third-party model keeps its
                    // Official binding -- and then forks it with the current
                    // model. Bind the fork to that model's route, exactly as
                    // thread/start would, as long as it runs in the same
                    // Codex that holds the source thread's history.
                    Err(forbidden @ BridgeError::ProviderSwitchForbidden { .. }) => {
                        let (pending, child_provider_id) =
                            self.pending_from_provider(params, None, false)?;
                        if pending.plane != binding.plane {
                            return Err(forbidden);
                        }
                        return Ok((pending.plane, Some(pending), Some(child_provider_id)));
                    }
                    Err(error) => return Err(error),
                };
                Ok((
                    binding.plane,
                    Some(PendingBinding {
                        plane: binding.plane,
                        provider_id: binding.provider_id,
                        model_id: params
                            .get("model")
                            .and_then(Value::as_str)
                            .unwrap_or(&binding.model_id)
                            .to_string(),
                        expected_thread_id: None,
                    }),
                    child_provider_id,
                ))
            }
            "initialize" | "model/list" | "account/read" | "config/read" => {
                Ok((ExecutionPlane::OfficialCodex, None, None))
            }
            method if super::contracts::is_official_thread_metadata(method) => {
                Ok((ExecutionPlane::OfficialCodex, None, None))
            }
            _ => {
                if let Some(thread_id) = find_thread_id(params) {
                    return Ok((self.require_binding(thread_id)?.plane, None, None));
                }
                if super::contracts::requires_thread(method) {
                    return Err(BridgeError::Protocol("thread owner is required".into()));
                }
                Ok((ExecutionPlane::OfficialCodex, None, None))
            }
        }
    }

    fn pending_from_provider(
        &self,
        params: &Value,
        expected_thread_id: Option<String>,
        allow_legacy_official_discovery: bool,
    ) -> Result<(PendingBinding, String), BridgeError> {
        let model_id = params
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let (provider_id, child_provider_id) = if let Some(route) =
            self.model_provider_map.resolve(model_id)
        {
            (route.provider_id.clone(), route.child_provider_id.clone())
        } else if let Some(provider_id) = params
            .get("modelProvider")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            let child_provider = if provider_id == "openai" || provider_id == "openai-official" {
                crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME.to_string()
            } else {
                provider_id.to_string()
            };
            (provider_id.to_string(), child_provider)
        } else if allow_legacy_official_discovery && model_id.trim().is_empty() {
            // Desktop versions predating the bridge resume existing
            // Official threads without either routing hint. Probe only
            // that legacy resume path against Official. A binding is not
            // persisted unless Official successfully returns the exact
            // requested thread id.
            (
                "openai-official".to_string(),
                crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME.to_string(),
            )
        } else {
            return Err(BridgeError::MissingRoutingAuthority);
        };
        let plane = match self.providers.classify(&provider_id)? {
            super::ProviderClass::Official => ExecutionPlane::OfficialCodex,
            super::ProviderClass::TrustedThirdParty => ExecutionPlane::EnhancedCodex,
        };
        Ok((
            PendingBinding {
                plane,
                provider_id,
                model_id: model_id.into(),
                expected_thread_id,
            },
            child_provider_id,
        ))
    }

    fn require_binding(&self, thread_id: &str) -> Result<ThreadRuntimeBinding, BridgeError> {
        self.store
            .get(thread_id)?
            .map(|binding| self.effective_binding(binding))
            .ok_or_else(|| BridgeError::UnboundThread(thread_id.into()))
    }

    fn effective_binding(&self, mut binding: ThreadRuntimeBinding) -> ThreadRuntimeBinding {
        // A bridge-only launch uses the shared task home through Official.
        // Preserve the durable historical binding instead of rewriting it.
        if self.enhanced_digest.is_empty() {
            binding.plane = ExecutionPlane::OfficialCodex;
            binding.runtime_digest = self.official_digest.clone();
        }
        binding
    }

    fn ensure_provider_does_not_switch(
        &self,
        params: &Value,
        binding: &ThreadRuntimeBinding,
    ) -> Result<Option<String>, BridgeError> {
        let model_id = params
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or(&binding.model_id);
        if let Some(route) = self.model_provider_map.resolve(model_id) {
            let is_same_official = (route.provider_id == "openai"
                || route.provider_id == "openai-official")
                && (binding.provider_id == "openai" || binding.provider_id == "openai-official");
            if route.provider_id != binding.provider_id && !is_same_official {
                return Err(BridgeError::ProviderSwitchForbidden {
                    thread_id: binding.thread_id.clone(),
                    bound: binding.provider_id.clone(),
                    requested: route.provider_id.clone(),
                });
            }
            return Ok(Some(route.child_provider_id.clone()));
        }
        if let Some(provider) = params.get("modelProvider").and_then(Value::as_str) {
            let is_same_official = (provider == "openai" || provider == "openai-official")
                && (binding.provider_id == "openai" || binding.provider_id == "openai-official");
            if provider != binding.provider_id && !is_same_official {
                return Err(BridgeError::ProviderSwitchForbidden {
                    thread_id: binding.thread_id.clone(),
                    bound: binding.provider_id.clone(),
                    requested: provider.into(),
                });
            }
        }
        Ok(None)
    }

    fn on_child_line(
        &mut self,
        plane: ExecutionPlane,
        line: &str,
    ) -> Result<Vec<BridgeAction>, BridgeError> {
        let mut value: Value = serde_json::from_str(line)?;
        if value.get("method").is_some() && value.get("id").is_some() {
            let original_id = value["id"].clone();
            let translated = format!("vellum:{}:{}", plane.as_str(), self.next_server_request);
            self.next_server_request += 1;
            let method = value["method"].as_str().unwrap_or_default().to_string();
            self.server_requests.insert(
                id_key(&Value::String(translated.clone())),
                (plane, original_id, method),
            );
            value["id"] = Value::String(translated);
            return Ok(vec![BridgeAction::ToClient(value)]);
        }
        if let Some(method) = value.get("method").and_then(Value::as_str) {
            let method = method.to_string();
            if method == "account/rateLimits/updated" {
                return Ok(Vec::new());
            }
            if method.starts_with("vellum/") {
                return Ok(self.absorb_vellum_notification(plane, &method, &value));
            }
            // A native collaboration spawn creates its child inside Codex, so
            // Desktop never sends the bridge a `thread/start` request for that
            // child. Learn the child binding from Codex's own typed lifecycle
            // item before applying the normal notification ownership gate.
            // Without this, the spawn card reaches Desktop but every child
            // notification and later `thread/read` is rejected as unbound,
            // leaving the official sub-agent conversation UI empty.
            self.bind_spawned_agent_threads(plane, &value)?;
            if method == "turn/completed" {
                if let Some(thread_id) = value.get("params").and_then(find_thread_id) {
                    let thread_id = thread_id.to_string();
                    self.close_turn(&thread_id);
                }
            }
            if let Some(thread_id) = notification_owner_thread_id(&method, &value) {
                if self.require_binding(thread_id)?.plane != plane {
                    return Ok(Vec::new());
                }
            } else if plane == ExecutionPlane::EnhancedCodex {
                // The Enhanced child shares the client connection with Official.
                // A notification it cannot tie to one of its own threads has no
                // addressee, so it stops here rather than reaching Desktop.
                self.journal
                    .record_rejected(&method, "enhanced notification has no bound thread");
                return Ok(Vec::new());
            }
            return Ok(vec![BridgeAction::ToClient(value)]);
        }
        if let Some(id) = value.get("id") {
            let key = id_key(id);
            if plane == ExecutionPlane::OfficialCodex {
                if let Some(retry) = self.official_resume_retries.remove(&key) {
                    if let Some(resent) =
                        self.resume_on_saved_third_party_route(&key, &retry, &value)?
                    {
                        return Ok(vec![resent]);
                    }
                    if refuses_switch_from_builtin_openai(&value) {
                        // Every other entry for this id stays: the resent
                        // request's answer settles the pending binding.
                        let reason = match retry.named {
                            Some(named) => match self.move_thread_provider(
                                &retry.thread_id,
                                BUILTIN_OPENAI_PROVIDER,
                                crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME,
                            ) {
                                Ok(()) => {
                                    self.official_resume_retries.insert(
                                        key,
                                        OfficialResumeRetry {
                                            thread_id: retry.thread_id,
                                            named: None,
                                            unnamed: retry.unnamed,
                                        },
                                    );
                                    return Ok(vec![BridgeAction::ToChild(
                                        ExecutionPlane::OfficialCodex,
                                        named,
                                    )]);
                                }
                                Err(error) => format!("could not move it to vellum-official: {error}"),
                            },
                            // Codex read the provider from somewhere other than
                            // the row, so put the row back to what it serves.
                            None => match self.move_thread_provider(
                                &retry.thread_id,
                                crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME,
                                BUILTIN_OPENAI_PROVIDER,
                            ) {
                                Ok(()) => "was still refused after the move; moved it back".into(),
                                Err(error) => format!(
                                    "was still refused after the move, and moving it back failed: {error}"
                                ),
                            },
                        };
                        self.journal.record_rejected(
                            "thread/resume",
                            format!(
                                "pre-Vellum thread {}: {reason}; resent on its saved table",
                                retry.thread_id
                            ),
                        );
                        return Ok(vec![BridgeAction::ToChild(
                            ExecutionPlane::OfficialCodex,
                            retry.unnamed,
                        )]);
                    }
                }
                if self.official_thread_loads.remove(&key) {
                    if let Some(thread) = value.pointer("/result/thread") {
                        let provider = thread.get("modelProvider").and_then(Value::as_str);
                        if let (Some(BUILTIN_OPENAI_PROVIDER), Some(thread_id)) =
                            (provider, thread.get("id").and_then(Value::as_str))
                        {
                            self.builtin_openai_threads.insert(thread_id.to_string());
                        }
                    }
                }
            }
            if self.shadow_requests.remove(&key) {
                if let Some(error) = value.get("error") {
                    self.attestation
                        .set_failure_reason(format!("enhanced initialize failed: {error}"));
                    let _ = self.attestation.flush();
                    return Ok(vec![BridgeAction::ToClient(json!({
                        "method": "vellum/runtimeFailed",
                        "params": {
                            "plane": plane.as_str(),
                            "message": error.to_string()
                        }
                    }))]);
                }
                self.attestation.mark_initialized(plane);
                let _ = self.attestation.flush();
                return Ok(Vec::new());
            }
            if self.initialize_requests.remove(&key) && value.get("error").is_none() {
                self.attestation.mark_initialized(plane);
                let _ = self.attestation.flush();
            }
            if self.account_reads.remove(&key) {
                self.route_desktop_backend_to_relay(&mut value);
            }
            if let Some(turn) = self.turn_requests.remove(&key) {
                // A refused `turn/start` never became a turn, so it closes on
                // the error even though a successful one waits for the
                // `turn/completed` notification.
                if turn.closes_on_response || value.get("error").is_some() {
                    self.close_turn(&turn.thread_id);
                }
            }
            if let Some(pending) = self.pending_bindings.remove(&key) {
                if pending.plane != plane {
                    return Err(BridgeError::Protocol(
                        "response came from wrong runtime".into(),
                    ));
                }
                if value.get("error").is_none() {
                    let returned = response_thread_id(&value)?;
                    if let Some(expected) = pending.expected_thread_id.as_deref() {
                        if expected != returned {
                            return Err(BridgeError::Protocol(format!(
                                "resume returned thread {returned}, expected {expected}"
                            )));
                        }
                    }
                    let digest = match plane {
                        ExecutionPlane::OfficialCodex => &self.official_digest,
                        ExecutionPlane::EnhancedCodex => &self.enhanced_digest,
                    };
                    let binding = ThreadRuntimeBinding::new(
                        returned,
                        plane,
                        digest,
                        pending.provider_id,
                        pending.model_id,
                        returned,
                        Utc::now().timestamp(),
                    );
                    if let Err(error) = self.store.insert_immutable(&binding) {
                        value = json_rpc_error(value["id"].clone(), -32071, error.to_string());
                    }
                }
            }
        }
        Ok(vec![BridgeAction::ToClient(value)])
    }

    /// Move a thread's saved provider and journal the change.
    fn move_thread_provider(
        &mut self,
        thread_id: &str,
        from: &str,
        to: &str,
    ) -> Result<(), String> {
        let codex_home = self
            .official_codex_home
            .as_deref()
            .ok_or("the Official CODEX_HOME is unknown")?;
        let database = move_saved_thread_provider(codex_home, thread_id, from, to)?;
        self.journal
            .record_thread_provider_moved(thread_id, from, to, &database);
        Ok(())
    }

    fn route_desktop_backend_to_relay(&self, response: &mut Value) {
        route_desktop_backend_to_relay(self.backend_relay.as_deref(), response);
    }

    fn bind_spawned_agent_threads(
        &mut self,
        plane: ExecutionPlane,
        notification: &Value,
    ) -> Result<(), BridgeError> {
        let Some(params) = notification.get("params") else {
            return Ok(());
        };

        // A native child announces its complete Thread object before the
        // parent's spawnAgent item is necessarily completed.  Waiting for the
        // later item leaves a real race: Desktop can observe or address the
        // child while it is still unbound, and the bridge used to discard that
        // first lifecycle notification.  `parentThreadId` is typed App Server
        // authority, so bind from it immediately and verify the child did not
        // silently select another provider table.
        if notification.get("method").and_then(Value::as_str) == Some("thread/started") {
            let Some(thread) = params.get("thread") else {
                return Err(BridgeError::Protocol(
                    "thread/started notification has no thread".into(),
                ));
            };
            let Some(parent_thread_id) = thread
                .get("parentThreadId")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
            else {
                return Ok(());
            };
            let child_thread_id = required_string(thread, "id")?;
            let actual_provider = required_string(thread, "modelProvider")?;
            let parent = self.require_binding(parent_thread_id)?;
            if parent.plane != plane {
                return Err(BridgeError::Protocol(format!(
                    "child thread {child_thread_id} was announced by the wrong runtime"
                )));
            }
            let expected_provider = self.child_provider_for_binding(&parent)?;
            // A parent Official loaded on the built-in table spawns its
            // children there too. Any other parent's child must match its route.
            let stays_on_builtin_openai = actual_provider == BUILTIN_OPENAI_PROVIDER
                && self.builtin_openai_threads.contains(parent_thread_id);
            if actual_provider != expected_provider && !stays_on_builtin_openai {
                return Err(BridgeError::ProviderSwitchForbidden {
                    thread_id: child_thread_id.into(),
                    bound: expected_provider,
                    requested: actual_provider.into(),
                });
            }
            if stays_on_builtin_openai {
                self.builtin_openai_threads
                    .insert(child_thread_id.to_string());
            }
            return self.inherit_child_binding(&parent, child_thread_id, &parent.model_id);
        }

        let Some(parent_thread_id) = find_thread_id(params) else {
            return Ok(());
        };
        let Some(item) = params.get("item") else {
            return Ok(());
        };

        let child_thread_ids = match item.get("type").and_then(Value::as_str) {
            Some("collabAgentToolCall")
                if item.get("tool").and_then(Value::as_str) == Some("spawnAgent") =>
            {
                let sender_thread_id = item
                    .get("senderThreadId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        BridgeError::Protocol(
                            "spawnAgent lifecycle item has no senderThreadId".into(),
                        )
                    })?;
                if sender_thread_id != parent_thread_id {
                    return Err(BridgeError::Protocol(format!(
                        "spawnAgent sender thread {sender_thread_id} does not match notification thread {parent_thread_id}"
                    )));
                }
                item.get("receiverThreadIds")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        BridgeError::Protocol(
                            "spawnAgent lifecycle item has no receiverThreadIds".into(),
                        )
                    })?
                    .iter()
                    .map(|thread_id| {
                        thread_id
                            .as_str()
                            .filter(|id| !id.trim().is_empty())
                            .ok_or_else(|| {
                                BridgeError::Protocol(
                                "spawnAgent receiverThreadIds contains a non-string or empty id"
                                    .into(),
                            )
                            })
                    })
                    .collect::<Result<Vec<_>, _>>()?
            }
            // Retain the pinned legacy lifecycle shape as a compatibility
            // authority. Current Desktop schemas accept both item variants.
            Some("subAgentActivity") => vec![item
                .get("agentThreadId")
                .and_then(Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| {
                    BridgeError::Protocol(
                        "subAgentActivity lifecycle item has no agentThreadId".into(),
                    )
                })?],
            _ => return Ok(()),
        };

        if child_thread_ids.is_empty() {
            return Ok(());
        }
        let parent = self.require_binding(parent_thread_id)?;
        if parent.plane != plane {
            return Err(BridgeError::Protocol(format!(
                "spawn lifecycle for thread {parent_thread_id} came from the wrong runtime"
            )));
        }
        let requested_model = item
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| !model.trim().is_empty())
            .unwrap_or(&parent.model_id);
        if let Some(route) = self.model_provider_map.resolve(requested_model) {
            let same_official = (route.provider_id == "openai"
                || route.provider_id == "openai-official")
                && (parent.provider_id == "openai" || parent.provider_id == "openai-official");
            if route.provider_id != parent.provider_id && !same_official {
                return Err(BridgeError::ProviderSwitchForbidden {
                    thread_id: parent_thread_id.into(),
                    bound: parent.provider_id.clone(),
                    requested: route.provider_id.clone(),
                });
            }
        } else if requested_model != parent.model_id {
            return Err(BridgeError::MissingRoutingAuthority);
        }
        for child_thread_id in child_thread_ids {
            // `thread/started` may already have committed this binding before
            // the lifecycle item arrives. The Thread schema carries the
            // provider but not the requested model, so retain the parent's
            // route authority here; the proxy separately validates any child
            // model override against that exact parent route.
            self.inherit_child_binding(&parent, child_thread_id, &parent.model_id)?;
        }
        Ok(())
    }

    fn child_provider_for_binding(
        &self,
        binding: &ThreadRuntimeBinding,
    ) -> Result<String, BridgeError> {
        if let Some(route) = self.model_provider_map.resolve(&binding.model_id) {
            return Ok(route.child_provider_id.clone());
        }
        Ok(plane_model_provider(binding.plane).to_string())
    }

    fn inherit_child_binding(
        &self,
        parent: &ThreadRuntimeBinding,
        child_thread_id: &str,
        model_id: &str,
    ) -> Result<(), BridgeError> {
        let child = ThreadRuntimeBinding::new(
            child_thread_id,
            parent.plane,
            parent.runtime_digest.clone(),
            parent.provider_id.clone(),
            model_id,
            child_thread_id,
            Utc::now().timestamp(),
        );
        self.store.insert_immutable(&child)?;
        Ok(())
    }

    /// `vellum/*` notifications are the Enhanced fork talking to Vellum, not to
    /// Codex Desktop. They are recorded here and go no further.
    fn absorb_vellum_notification(
        &mut self,
        plane: ExecutionPlane,
        method: &str,
        value: &Value,
    ) -> Vec<BridgeAction> {
        let params = value.get("params").cloned().unwrap_or(Value::Null);
        if plane != ExecutionPlane::EnhancedCodex {
            self.journal
                .record_rejected(method, "only the Enhanced child may report enhanced state");
            return Vec::new();
        }
        match method {
            ENHANCED_IDENTITY_NOTIFICATION => match parse_enhanced_identity(&params) {
                Ok(identity) => {
                    self.journal.record_identity(&identity);
                    self.attestation.set_enhanced_identity(identity);
                    let _ = self.attestation.flush();
                }
                Err(reason) => self.journal.record_rejected(method, reason),
            },
            ENHANCED_EVENT_NOTIFICATION => match parse_enhanced_event(&params) {
                Ok(event) => {
                    if event.name == EnhancedEventKind::SessionFeaturesApplied.name() {
                        self.attestation.record_session_features_applied();
                    }
                    self.journal.record_event(event);
                }
                Err(reason) => self.journal.record_rejected(method, reason),
            },
            _ => self
                .journal
                .record_rejected(method, "not part of the enhanced notification contract"),
        }
        Vec::new()
    }
}

/// Whether a `thread/resume` error is Codex refusing to move a thread saved on
/// the built-in `openai` table to `vellum-official`.
///
/// Desktop recorded its threads on `openai` before Vellum routed them. From
/// Codex 0.171 resume keeps the saved table and refuses any other ("Cannot
/// change this thread's model provider from `openai` to `vellum-official` on
/// resume"), which Desktop shows as a broken config.toml, and no App Server
/// method rewrites a thread's saved table. Earlier cores did move the thread,
/// so the bridge still names Vellum's table first.
///
/// On this refusal the bridge moves the thread's saved provider in Codex's
/// state database (see `move_saved_thread_provider`) and asks again, so the
/// thread joins Vellum's account choice and quota pool like any thread started
/// under Vellum. If the move fails, or Official still refuses, it resends
/// without a provider: the thread then resumes on `openai` and runs straight
/// to OpenAI on the account Desktop is signed in to.
/// The table a thread is saved on, when Official refused to resume it on
/// `vellum-official`.
fn refused_switch_from(response: &Value) -> Option<String> {
    let message = response.pointer("/error/message").and_then(Value::as_str)?;
    let rest = message
        .split("Cannot change this thread's model provider from `")
        .nth(1)?;
    let (from, rest) = rest.split_once('`')?;
    let expected_tail = format!(
        " to `{}` on resume",
        crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME
    );
    (rest.starts_with(&expected_tail) && !from.is_empty()).then(|| from.to_string())
}

/// The model a thread was last saved with, read from the newest Codex state
/// database without writing to it. Only a row still on `provider` counts.
fn saved_thread_model(
    codex_home: &Path,
    thread_id: &str,
    provider: &str,
) -> Result<String, String> {
    let database = newest_state_database(codex_home)?;
    let connection = rusqlite::Connection::open_with_flags(
        &database,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("cannot open the state database: {error}"))?;
    connection
        .busy_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| error.to_string())?;
    connection
        .query_row(
            "SELECT model FROM threads WHERE id = ?1 AND model_provider = ?2",
            rusqlite::params![thread_id, provider],
            |row| row.get::<_, Option<String>>(0),
        )
        .map_err(|error| format!("no saved row: {error}"))?
        .filter(|model| !model.trim().is_empty())
        .ok_or_else(|| "no saved model".to_string())
}

/// Codex versions its state database file name (`state_<n>.sqlite`) and
/// serves the newest.
fn newest_state_database(codex_home: &Path) -> Result<PathBuf, String> {
    std::fs::read_dir(codex_home)
        .map_err(|error| format!("cannot list {}: {error}", codex_home.display()))?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let version = name
                .strip_prefix("state_")?
                .strip_suffix(".sqlite")?
                .parse::<u32>()
                .ok()?;
            Some((version, entry.path()))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
        .ok_or_else(|| "no Codex state database".to_string())
}

fn refuses_switch_from_builtin_openai(response: &Value) -> bool {
    let refusal = format!(
        "Cannot change this thread's model provider from `{BUILTIN_OPENAI_PROVIDER}` to `{}` on resume",
        crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME
    );
    response
        .pointer("/error/message")
        .and_then(Value::as_str)
        .is_some_and(|message| message.contains(&refusal))
}

/// Move one thread's saved provider in Codex's state database, the record
/// resume reads before the rollout.
///
/// Only the `threads` row changes. The rollout's session metadata keeps the
/// old provider: Codex indexes thread history by byte offsets into the rollout,
/// so rewriting its first line would shift every later offset. Should Codex
/// ever rebuild the row from the rollout, the thread is back on `openai` and
/// the bridge's fallback opens it there.
///
/// Codex versions the database file name (`state_<n>.sqlite`) and serves the
/// newest, so only that one is changed, and only from the expected provider.
/// The file is opened for writing but never created, and a busy timeout lets
/// the running Official child finish its own write first.
fn move_saved_thread_provider(
    codex_home: &Path,
    thread_id: &str,
    from: &str,
    to: &str,
) -> Result<PathBuf, String> {
    let database = newest_state_database(codex_home)?;
    let connection = rusqlite::Connection::open_with_flags(
        &database,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| format!("cannot open the state database: {error}"))?;
    connection
        .busy_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| error.to_string())?;
    let moved = connection
        .execute(
            "UPDATE threads SET model_provider = ?1 WHERE id = ?2 AND model_provider = ?3",
            rusqlite::params![to, thread_id, from],
        )
        .map_err(|error| format!("cannot update the thread: {error}"))?;
    if moved != 1 {
        return Err(format!("no thread {thread_id} saved on {from}"));
    }
    Ok(database)
}

/// `thread/list` without a provider filter lists only the provider the
/// answering core selects. Official answers every list and selects
/// `vellum-official` (see [`child_model_provider_args`]), so Desktop's recent
/// and archived lists, which send `modelProviders: null`, would drop every
/// third-party thread; while the shared config selected `vellum` they dropped
/// every Official one instead. Name both of Vellum's tables.
///
/// Codex ignores the provider filter for relation queries (children,
/// descendants, attached threads). An explicit filter would start applying it
/// there, so those requests stay as sent.
fn list_threads_of_both_vellum_providers(request: &mut Value) {
    if request.get("method").and_then(Value::as_str) != Some("thread/list") {
        return;
    }
    let Some(params) = request.get_mut("params").and_then(Value::as_object_mut) else {
        return;
    };
    let unfiltered = params.get("modelProviders").is_none_or(Value::is_null);
    let relation = ["parentThreadId", "ancestorThreadId", "attachedToThreadId"]
        .iter()
        .any(|key| params.get(*key).is_some_and(|value| !value.is_null()));
    if unfiltered && !relation {
        params.insert(
            "modelProviders".into(),
            json!([
                crate::codex::VELLUM_OFFICIAL_PROVIDER_NAME,
                crate::codex::VELLUM_PROVIDER_NAME
            ]),
        );
    }
}

/// Desktop now includes `thread_context`, which its Official core explicitly
/// ignores. The pinned Enhanced core rejects that unknown field before loading
/// any feature config. At the same thread RPC boundary, downgrade the known
/// boolean-only features too. Do not disable Guardian, flatten arbitrary feature
/// maps or discard active/future review settings.
fn normalize_enhanced_guardian_config(plane: ExecutionPlane, request: &mut Value) {
    if plane != ExecutionPlane::EnhancedCodex
        || !matches!(
            request.get("method").and_then(Value::as_str),
            Some("thread/start" | "thread/resume" | "thread/fork")
        )
    {
        return;
    }
    let Some(config) = request
        .pointer_mut("/params/config")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    normalize_enhanced_boolean_features(config);
    config.remove("features.guardianv2.thread_context");
    if let Some(guardian) = config
        .get_mut("features.guardianv2")
        .and_then(Value::as_object_mut)
    {
        guardian.remove("thread_context");
    }
    if let Some(guardian) = config
        .get_mut("features")
        .and_then(|features| features.get_mut("guardianv2"))
        .and_then(Value::as_object_mut)
    {
        guardian.remove("thread_context");
    }
}

// Desktop negotiates against Official's version. Enhanced 0.2.10 still
// accepts only booleans for these features. Do not flatten arbitrary maps:
// guardianv2 and multi_agent_v2 support structured configuration on both cores.
const ENHANCED_BOOLEAN_FEATURES: &[&str] = &["async_compaction"];

fn normalize_enhanced_boolean_features(config: &mut serde_json::Map<String, Value>) {
    for feature in ENHANCED_BOOLEAN_FEATURES {
        let key = format!("features.{feature}");
        let prefix = format!("{key}.");
        let direct_boolean = config.get(&key).is_some_and(Value::is_boolean);
        let enabled = config
            .get(&format!("{key}.enabled"))
            .and_then(Value::as_bool);
        config.retain(|name, _| !name.starts_with(&prefix));
        if let Some(value) = config.get_mut(&key) {
            if let Some(map) = value.as_object() {
                *value = Value::Bool(map.get("enabled").and_then(Value::as_bool) == Some(true));
            }
        }
        if let Some(value) = config
            .get_mut("features")
            .and_then(|features| features.get_mut(*feature))
        {
            if let Some(map) = value.as_object() {
                *value = Value::Bool(map.get("enabled").and_then(Value::as_bool) == Some(true));
            }
        }
        // A direct boolean is already valid: preserve it even if obsolete
        // child keys coexist. Otherwise retain a boolean .enabled override.
        if !direct_boolean {
            if let Some(enabled) = enabled {
                config.insert(key, Value::Bool(enabled));
            }
        }
    }
}

fn find_thread_id(params: &Value) -> Option<&str> {
    params
        .get("threadId")
        .or_else(|| params.get("conversationId"))
        .and_then(Value::as_str)
}

fn notification_owner_thread_id<'a>(method: &str, value: &'a Value) -> Option<&'a str> {
    let params = value.get("params")?;
    find_thread_id(params).or_else(|| {
        (method == "thread/started"
            && params
                .pointer("/thread/parentThreadId")
                .and_then(Value::as_str)
                .is_some())
        .then(|| params.pointer("/thread/id").and_then(Value::as_str))
        .flatten()
    })
}

fn response_thread_id(value: &Value) -> Result<&str, BridgeError> {
    value
        .pointer("/result/thread/id")
        .or_else(|| value.pointer("/result/threadId"))
        .and_then(Value::as_str)
        .ok_or_else(|| BridgeError::Protocol("thread response did not contain a thread id".into()))
}

fn required_string<'a>(value: &'a Value, key: &str) -> Result<&'a str, BridgeError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| BridgeError::Protocol(format!("missing required {key}")))
}

fn json_rpc_error(id: Value, code: i64, message: String) -> Value {
    json!({"id": id, "error": {"code": code, "message": message}})
}

fn client_error(line: &str, error: &BridgeError) -> Value {
    let id = serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|value| value.get("id").cloned())
        .unwrap_or(Value::Null);
    json_rpc_error(id, -32070, error.to_string())
}

fn id_key(id: &Value) -> String {
    serde_json::to_string(id).unwrap_or_else(|_| "null".into())
}

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("{plane:?} Codex executable is unavailable: {}", path.display())]
    ExecutableUnavailable {
        plane: ExecutionPlane,
        path: PathBuf,
    },
    #[error("cannot start {plane:?} Codex from {}: {source}", path.display())]
    Spawn {
        plane: ExecutionPlane,
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0:?} Codex did not expose stdio pipes")]
    MissingPipe(ExecutionPlane),
    #[error("delegated Codex command failed with exit code {0:?}")]
    DelegatedCommandFailed(Option<i32>),
    #[error("app-server protocol error: {0}")]
    Protocol(String),
    #[error(
        "app-server protocol error: thread/start requires a mapped model or trusted modelProvider"
    )]
    MissingRoutingAuthority,
    #[error("thread {0} has no immutable runtime binding")]
    UnboundThread(String),
    #[error("{plane:?} Codex is not running; this request fails closed rather than falling back to the other runtime")]
    RuntimeUnavailable { plane: ExecutionPlane },
    #[error("thread {thread_id} is bound to provider {bound}; switching to {requested} requires a new thread")]
    ProviderSwitchForbidden {
        thread_id: String,
        bound: String,
        requested: String,
    },
    #[error(transparent)]
    LaunchManifest(#[from] LaunchManifestError),
    #[error(transparent)]
    Router(#[from] super::RouterError),
    #[error(transparent)]
    Binding(#[from] super::BindingStoreError),
    #[error(transparent)]
    ModelProviderMap(#[from] super::model_provider_map::ModelProviderMapError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
#[path = "app_server_bridge_tests.rs"]
mod tests;
