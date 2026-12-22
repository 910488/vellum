use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{ModelRoute, ProviderKind, Route};

use super::attestation::{BridgeAttestationV1, BridgeLifecycle};
use super::env_lease::{self, ReleaseOutcome};
use super::launch_manifest::{
    sha256_file, LaunchManifestV1, OfficialSuccessor, RuntimeBinaryIdentity, ATTESTATION_FILE,
    LAUNCH_MANIFEST_SCHEMA_VERSION, QUALIFICATION_JOURNAL_FILE,
};
use super::process_info::pid_is_alive;
use super::ThreadRuntimeBindingStore;
use super::TrustedModelProviderMap;

const SETTINGS_FILE: &str = "enhanced-runtime/desktop.json";
const MODEL_MAP_FILE: &str = "enhanced-runtime/model-provider-map.json";
const BINDING_DB_FILE: &str = "enhanced-runtime/thread-bindings.sqlite3";
/// Name of the packaged stdio bridge that ships beside the Vellum executable.
pub const BRIDGE_EXECUTABLE_STEM: &str = "vellum-codex-app-server";

/// The hashed conversation keys of every thread the bridge has bound.
/// Missing or unreadable metadata stays unknown; callers must not infer that
/// a third-party route was adopted merely because the provider is third-party.
pub(crate) fn bridged_conversations(data_root: &Path) -> HashSet<String> {
    let path = data_root.join(BINDING_DB_FILE);
    if !path.exists() {
        return HashSet::new();
    }
    let bindings = ThreadRuntimeBindingStore::open(path)
        .and_then(|store| store.list())
        .unwrap_or_default();
    bindings
        .iter()
        .flat_map(|binding| [&binding.thread_id, &binding.native_thread_id])
        .filter_map(|raw| crate::history::conversation_key_from_raw(Some(raw)))
        .collect()
}

/// What the last arming recorded. Earlier versions stored more fields here,
/// an on/off switch among them; those are ignored.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesktopRuntimeSettings {
    official_codex_executable: PathBuf,
    bridge_executable: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopRuntimeStatus {
    /// The recorded Official core and bridge exist and verify.
    pub bridge_prepared: bool,
    /// A live bridge on the prepared launch, running from the configured
    /// executable with Codex Desktop as its parent.
    pub bridge_observed: bool,
    /// Codex Desktop is going through a Vellum bridge right now, whatever
    /// launch that bridge belongs to.
    pub serving: bool,
    /// Whether CODEX_CLI_PATH is owned, cleanly released, foreign, or an
    /// orphaned Vellum bridge left by an older build.
    pub environment_state: String,
    /// Restarting Codex Desktop is both needed and sufficient.
    pub restart_required: bool,
    pub launch_id: Option<String>,
    pub bridge_state: Option<String>,
    pub bridge_pid: Option<u32>,
    pub official_child_pid: Option<u32>,
    pub official_codex_executable: Option<PathBuf>,
    /// The live launch is running a core that the stored settings no longer
    /// name -- Codex Desktop replaced its own install underneath it. Kept as
    /// its own field rather than left as prose in `blockers` because Vellum
    /// repairs this one itself, and a repair needs a condition it can test.
    pub launch_core_drift: bool,
    pub blockers: Vec<String>,
}

/// The bridge status the UI reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopBridgeStatus {
    pub restart_required: bool,
    pub serving: bool,
    pub bridge_state: Option<String>,
    pub bridge_pid: Option<u32>,
    pub official_child_pid: Option<u32>,
    pub official_codex_executable: Option<String>,
    pub blockers: Vec<String>,
}

impl From<DesktopRuntimeStatus> for DesktopBridgeStatus {
    fn from(status: DesktopRuntimeStatus) -> Self {
        Self {
            restart_required: status.restart_required,
            serving: status.serving,
            bridge_state: status.bridge_state,
            bridge_pid: status.bridge_pid,
            official_child_pid: status.official_child_pid,
            official_codex_executable: status
                .official_codex_executable
                .map(|path| path.display().to_string()),
            blockers: status.blockers,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DesktopRuntimeLaunch {
    pub bridge_executable: PathBuf,
    pub launch_id: String,
    pub manifest_path: PathBuf,
    pub attestation_path: PathBuf,
}

/// SHA-256 of the bridge sidecar this build shipped, recorded by `build.rs`.
///
/// Empty for a plain `cargo build`, which stages no sidecar; a packaged release
/// always has it, and `verify_settings` then refuses any other bridge binary.
pub fn bundled_bridge_sha256() -> Option<&'static str> {
    let recorded = env!("VELLUM_BUNDLED_BRIDGE_SHA256");
    (!recorded.is_empty()).then_some(recorded)
}

/// The bridge that shipped with this Vellum install. `CODEX_CLI_PATH` points
/// here, so it must be a real sibling file rather than a mode flag on the
/// Desktop binary.
pub fn packaged_bridge_executable() -> Option<PathBuf> {
    let relative = env!("VELLUM_BUNDLED_BRIDGE_RELATIVE_PATH");
    if relative.is_empty() {
        return None;
    }
    #[cfg(debug_assertions)]
    {
        let staged = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative);
        if staged.is_file() {
            return Some(staged);
        }
    }
    let name = Path::new(relative).file_name()?;
    // A dev build leaves it beside the executable; an installed build gets it
    // from the bundled `binaries/` resource directory.
    let candidates = crate::install_paths::bundled_binary_candidates(name);

    // Name and location do not identify this file; its bytes do.
    //
    // An install can hold more than one binary called
    // `vellum-codex-app-server.exe`. Vellum builds it twice by design -- once
    // into an isolated target directory, staged into `binaries/` and hashed
    // into this host, and once as an ordinary workspace bin that the bundler
    // also copies next to the executable. Two separate compilations of the
    // same source are not byte-identical, and a stale copy left by an earlier
    // install is a third way to get a same-named impostor.
    //
    // Picking by position meant picking the sibling, which is the one this
    // release did *not* record -- so `verify_settings` refused the bridge, and
    // arming failed with a hash mismatch that named no file.
    // Ask for the bytes this release shipped and the question answers itself.
    if let Some(expected) = bundled_bridge_sha256() {
        let matching = candidates.iter().find(|candidate| {
            candidate.is_file()
                && hex_sha256_file(candidate)
                    .is_ok_and(|digest| format!("sha256:{digest}") == expected)
        });
        if let Some(matching) = matching {
            return Some(matching.clone());
        }
    }

    // No recorded digest (a plain `cargo build`), or nothing matched. Fall back
    // to first-found so the failure stays the explicit hash mismatch downstream
    // rather than "no bridge at all", which would name the wrong problem.
    candidates.into_iter().find(|candidate| candidate.is_file())
}

/// Gives `CODEX_CLI_PATH` back with the three-way rule. The local Proxy owns
/// the data plane the bridge depends on, so stopping that Proxy must disarm
/// future Codex Desktop launches. A later Proxy start arms them again.
pub fn release_desktop_launch(
    data_root: &Path,
) -> Result<ReleaseOutcome, DesktopRuntimeManagerError> {
    let outcome = match read_settings(data_root)? {
        Some(settings) => {
            env_lease::release_configured_bridge(data_root, &settings.bridge_executable)
        }
        None => env_lease::release(data_root),
    }
    .map_err(|error| DesktopRuntimeManagerError::EnvironmentLease(error.to_string()))?;
    Ok(outcome)
}

/// The launch lease is owned by the local Proxy, not by a Settings toggle or a
/// Codex restart button: the environment must not stay armed after the Proxy
/// stops.
pub fn desktop_launch_desire(proxy_running: bool) -> DesktopLaunchDesire {
    if proxy_running {
        DesktopLaunchDesire::Arm
    } else {
        DesktopLaunchDesire::Disarm
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopLaunchDesire {
    Arm,
    Disarm,
}

/// Arm the verified bridge whenever the Proxy is serving, and restore the
/// native Codex launch path whenever it is not.
///
/// The bridge and Official core paths are resolved anew on every arming,
/// because both go stale with nobody touching them: every build stages a new
/// hash-named bridge sidecar, and Codex Desktop updates its own core into a new
/// hash-named directory.
pub fn sync_desktop_launch(
    data_root: &Path,
    routes: &[Route],
    models: &[ModelRoute],
    proxy_running: bool,
) -> Result<Option<DesktopRuntimeLaunch>, DesktopRuntimeManagerError> {
    match desktop_launch_desire(proxy_running) {
        DesktopLaunchDesire::Arm => {
            sync_proxy_desktop_launch(data_root, routes, models, || Ok(())).map(Some)
        }
        DesktopLaunchDesire::Disarm => {
            release_desktop_launch(data_root)?;
            Ok(None)
        }
    }
}

pub fn desktop_runtime_status(data_root: &Path) -> DesktopRuntimeStatus {
    // A Codex Desktop that updated itself since the last arming would otherwise
    // show a stale-path blocker on a card with no control that could fix it.
    // Ignored on failure: this is a repair, and a status read that cannot
    // repair should still report.
    let _ = roll_forward_official_successor(data_root);
    let _ = adopt_discovered_official(data_root);
    match read_settings(data_root) {
        Ok(Some(settings)) => status_for_settings(data_root, &settings),
        Ok(None) => unconfigured_status(),
        Err(error) => empty_status(vec![error.to_string()]),
    }
}

/// The attestation of whatever bridge is serving Codex Desktop at this moment.
///
/// `is_live` is what makes this safe to gate a restart on: a bridge that has
/// already exited leaves its last attestation behind, and treating that file as
/// current would refuse every restart from then on.
pub fn live_bridge_attestation(data_root: &Path) -> Option<BridgeAttestationV1> {
    let attestation = BridgeAttestationV1::read(&data_root.join(ATTESTATION_FILE)).ok()?;
    attestation.is_live().then_some(attestation)
}

/// The attestation of a bridge that died under a Codex Desktop that is still
/// running.
///
/// An update restart ends every bundled sidecar so the binaries can be
/// replaced. Desktop normally starts a new bridge within a second, but when it
/// does not, nothing on disk says so: the attestation of the dead bridge is
/// simply "not live", the same answer as "no Desktop at all". The difference
/// is the recorded parent -- the Desktop process that spawned the bridge is
/// still there and has nothing to talk to.
///
/// A bridge that stopped cleanly is Desktop's own doing and is left out; only
/// a state the bridge never got to finish writing counts as lost.
pub fn lost_bridge_attestation(data_root: &Path) -> Option<BridgeAttestationV1> {
    let attestation = BridgeAttestationV1::read(&data_root.join(ATTESTATION_FILE)).ok()?;
    bridge_was_lost(
        &attestation,
        pid_is_alive(attestation.bridge_pid),
        recorded_desktop_parent_is_up(&attestation),
    )
    .then_some(attestation)
}

pub(crate) fn bridge_was_lost(
    attestation: &BridgeAttestationV1,
    bridge_alive: bool,
    parent_up: bool,
) -> bool {
    !matches!(attestation.state, BridgeLifecycle::Stopped) && !bridge_alive && parent_up
}

fn recorded_desktop_parent_is_up(attestation: &BridgeAttestationV1) -> bool {
    let Some(recorded) = attestation.parent_executable.as_deref() else {
        return false;
    };
    attestation.parent_pid != 0
        && pid_is_alive(attestation.parent_pid)
        && super::process_info::executable_of(attestation.parent_pid).is_some_and(|live| {
            canonical(&live) == canonical(recorded) && is_known_codex_desktop_executable(&live)
        })
}

/// Writes the launch manifest, takes the `CODEX_CLI_PATH` lease, and returns
/// the launch identity the caller must then observe in the attestation.
///
/// Verification is expensive and runs without holding the lifecycle lock.
/// Every shared-state write is deferred until the caller admits this
/// generation, and the returned guard lives through the final lease commit.
pub(crate) fn sync_proxy_desktop_launch<G>(
    data_root: &Path,
    routes: &[Route],
    models: &[ModelRoute],
    commit_guard: impl FnOnce() -> Result<G, DesktopRuntimeManagerError>,
) -> Result<DesktopRuntimeLaunch, DesktopRuntimeManagerError> {
    let official = crate::desktop_codex::desktop_identity()
        .map_err(|error| DesktopRuntimeManagerError::DesktopProbe(error.to_string()))?;
    let settings =
        proxy_launch_settings(PathBuf::from(official.binary), packaged_bridge_executable())?;
    prepare_desktop_launch(data_root, routes, models, settings, commit_guard)
}

struct LaunchProviders {
    official_ids: BTreeSet<String>,
    third_party_ids: BTreeSet<String>,
}

/// The provider tables a launch serves.
///
/// The Official provider is always among them: the bridge is what points
/// Desktop's backend at the relay that keeps the send button usable when the
/// signed-in account runs out, so a launch is armed whatever routes exist.
fn launch_providers(routes: &[Route]) -> LaunchProviders {
    LaunchProviders {
        official_ids: BTreeSet::from(["openai-official".to_string()]),
        third_party_ids: routes
            .iter()
            .filter(|route| route.provider_kind != ProviderKind::Official)
            .map(|route| route.id.clone())
            .collect(),
    }
}

fn proxy_launch_settings(
    official: PathBuf,
    bridge: Option<PathBuf>,
) -> Result<DesktopRuntimeSettings, DesktopRuntimeManagerError> {
    Ok(DesktopRuntimeSettings {
        official_codex_executable: official,
        bridge_executable: bridge.ok_or(DesktopRuntimeManagerError::PackagedBridgeUnavailable)?,
    })
}

fn prepare_desktop_launch<G>(
    data_root: &Path,
    routes: &[Route],
    models: &[ModelRoute],
    settings: DesktopRuntimeSettings,
    commit_guard: impl FnOnce() -> Result<G, DesktopRuntimeManagerError>,
) -> Result<DesktopRuntimeLaunch, DesktopRuntimeManagerError> {
    let official_digest = verify_settings(&settings)?;
    let model_map = TrustedModelProviderMap::from_catalog(routes, models);
    let model_map_path = data_root.join(MODEL_MAP_FILE);
    let model_map_bytes = serde_json::to_vec_pretty(&model_map)?;

    let LaunchProviders {
        official_ids,
        third_party_ids,
    } = launch_providers(routes);

    let launch_id = ulid::Ulid::new().to_string();
    let manifest = LaunchManifestV1 {
        schema_version: LAUNCH_MANIFEST_SCHEMA_VERSION,
        launch_id: launch_id.clone(),
        created_at: chrono::Utc::now().timestamp(),
        official: RuntimeBinaryIdentity {
            artifact_sha256: official_digest.clone(),
            executable: settings.official_codex_executable.clone(),
            runtime_digest: official_digest,
            codex_home: official_codex_home(),
        },
        model_provider_map_sha256: format!("sha256:{:x}", Sha256::digest(&model_map_bytes)),
        model_provider_map_path: model_map_path,
        binding_db: data_root.join(BINDING_DB_FILE),
        official_provider_ids: official_ids.into_iter().collect(),
        third_party_provider_ids: third_party_ids.into_iter().collect(),
        attestation_path: data_root.join(ATTESTATION_FILE),
        qualification_journal_path: data_root.join(QUALIFICATION_JOURNAL_FILE),
        relay: packaged_relay(),
        official_successors: Vec::new(),
        official_helpers: super::launch_manifest::official_helpers(
            &settings.official_codex_executable,
        ),
    };
    let manifest_path = LaunchManifestV1::path_in(data_root);
    // Approved successors carry over. Fresh ones come from the steward.
    let mut manifest = manifest;
    if let Ok(existing) = LaunchManifestV1::read(&manifest_path) {
        // Re-arming a partially cleaned directory must not forget its helpers.
        if existing.official.artifact_sha256 == manifest.official.artifact_sha256 {
            manifest
                .official_helpers
                .extend(existing.official_helpers.clone());
            manifest.official_helpers.sort();
            manifest.official_helpers.dedup();
        }
        let pinned = manifest.official.artifact_sha256.clone();
        manifest.official_successors = existing
            .official_successors
            .into_iter()
            .filter(|successor| successor.artifact_sha256 != pinned)
            .collect();
    }

    let _commit_guard = commit_guard()?;
    record_settings(data_root, &settings)?;
    model_map.write(&manifest.model_provider_map_path)?;

    // Keep the launch identity of a bridge that is already serving this exact
    // configuration.
    //
    // The launch id is what proves "the Desktop that came back is running the
    // thing we prepared", so it has to change whenever anything it describes
    // changes. But it was being minted on *every* call, including calls that
    // would describe byte-for-byte the same launch — and since adoption is
    // judged by `attestation.matches_launch(manifest.launch_id)`, re-minting
    // told the screen that a healthy, adopted bridge was no longer ours. The
    // user then restarted Codex Desktop to fix it, which prepared yet another
    // launch, which invalidated it again.
    //
    // Reuse is only safe when the manifest we would write is identical apart
    // from its identity, and something live is actually on it. Both halves
    // matter: identical content means the id still describes what is running,
    // and a live adopted attestation means there is a launch to keep.
    let manifest = match recorded_launch(&manifest_path, &manifest) {
        Some(existing) => match BridgeAttestationV1::read(&existing.attestation_path) {
            Ok(attestation)
                if attestation.matches_launch(&existing.launch_id)
                    && attestation.is_live()
                    && adopted_by_codex_desktop(&attestation) =>
            {
                existing
            }
            _ => {
                manifest.write(&manifest_path)?;
                manifest
            }
        },
        _ => {
            manifest.write(&manifest_path)?;
            manifest
        }
    };
    let launch_id = manifest.launch_id.clone();

    // The manifest has to exist before the lease: Codex Desktop can start the
    // bridge the instant the environment changes.
    env_lease::acquire(
        data_root,
        &settings.bridge_executable.to_string_lossy(),
        &launch_id,
    )
    .map_err(|error| DesktopRuntimeManagerError::EnvironmentLease(error.to_string()))?;

    Ok(DesktopRuntimeLaunch {
        bridge_executable: settings.bridge_executable,
        launch_id,
        manifest_path,
        attestation_path: manifest.attestation_path,
    })
}

/// The launch on disk, when it is the one `wanted` describes.
///
/// A manifest in the earlier format never is. The bridge running from it may
/// keep a second core alive, and it cannot read the manifests written now, so
/// it would miss every model enabled later. A new launch id is what makes the
/// status ask for the Codex restart that replaces that bridge.
fn recorded_launch(path: &Path, wanted: &LaunchManifestV1) -> Option<LaunchManifestV1> {
    let existing = LaunchManifestV1::read(path).ok()?;
    (same_launch_content(&existing, wanted) && !LaunchManifestV1::is_earlier_format(path))
        .then_some(existing)
}

/// The launch on disk, when it may be updated in place. One in the earlier
/// format has to wait for the next arming to replace it: rewriting it would
/// make its bridge look like it is on a current launch.
fn updatable_launch(path: &Path) -> Option<LaunchManifestV1> {
    LaunchManifestV1::read(path)
        .ok()
        .filter(|_| !LaunchManifestV1::is_earlier_format(path))
}

/// Stores what this launch was built from.
///
/// The lease is handed back under the old bridge's own name first. Once the
/// settings stop naming that file, nothing else can release what it took.
fn record_settings(
    data_root: &Path,
    settings: &DesktopRuntimeSettings,
) -> Result<(), DesktopRuntimeManagerError> {
    if let Some(previous) = read_settings(data_root)? {
        if previous.bridge_executable != settings.bridge_executable {
            env_lease::release_configured_bridge(data_root, &previous.bridge_executable)
                .map_err(|error| DesktopRuntimeManagerError::EnvironmentLease(error.to_string()))?;
        }
    }
    write_settings(data_root, settings)
}

fn write_settings(
    data_root: &Path,
    settings: &DesktopRuntimeSettings,
) -> Result<(), DesktopRuntimeManagerError> {
    let path = data_root.join(SETTINGS_FILE);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut stored = serde_json::to_value(settings)?;
    // Versions that ran a second core refuse a file without these fields, and
    // then cannot arm their bridge. These values keep a reinstalled older
    // version working; this one never reads them.
    stored["enabled"] = true.into();
    stored["bridgeOnly"] = true.into();
    stored["enhancedCodexExecutable"] = "".into();
    super::atomic::write_atomic(&path, &serde_json::to_vec_pretty(&stored)?)?;
    Ok(())
}

/// Do two manifests describe the same launch, ignoring which launch it is?
///
/// Written as a full destructuring rather than a field list so that adding a
/// field to the manifest fails to compile here. A field that this forgets to
/// compare is a field that can change under a reused launch id — which is the
/// one thing the id is supposed to rule out.
fn same_launch_content(left: &LaunchManifestV1, right: &LaunchManifestV1) -> bool {
    let LaunchManifestV1 {
        schema_version,
        // Identity, not content: these are exactly what reuse preserves.
        launch_id: _,
        created_at: _,
        official,
        model_provider_map_path,
        model_provider_map_sha256,
        binding_db,
        official_provider_ids,
        third_party_provider_ids,
        attestation_path,
        qualification_journal_path,
        relay,
        // Approvals for cores Desktop may move to later. They describe no
        // process that is running now, and they are refreshed in place.
        official_successors: _,
        official_helpers,
    } = left;
    *official_helpers == right.official_helpers
        && *schema_version == right.schema_version
        && *official == right.official
        && *model_provider_map_path == right.model_provider_map_path
        && *model_provider_map_sha256 == right.model_provider_map_sha256
        && *binding_db == right.binding_db
        && *official_provider_ids == right.official_provider_ids
        && *third_party_provider_ids == right.third_party_provider_ids
        && *attestation_path == right.attestation_path
        && *qualification_journal_path == right.qualification_journal_path
        && *relay == right.relay
}

/// Reads the attestation for the launch Vellum most recently prepared.
pub fn observed_launch(data_root: &Path) -> Option<(LaunchManifestV1, BridgeAttestationV1)> {
    let manifest = LaunchManifestV1::read(&LaunchManifestV1::path_in(data_root)).ok()?;
    let attestation = BridgeAttestationV1::read(&manifest.attestation_path).ok()?;
    Some((manifest, attestation))
}

/// Whether a bridge attestation proves Codex Desktop adopted the bridge.
///
/// A bridge started by Vellum or by a gate runner is a real bridge, but it is
/// not evidence that the packaged app is using it. Only a Desktop parent is.
pub fn adopted_by_codex_desktop(attestation: &BridgeAttestationV1) -> bool {
    let Some(recorded_parent) = attestation.parent_executable.as_deref() else {
        return false;
    };
    let Some(live_parent_pid) = super::process_info::parent_pid(attestation.bridge_pid) else {
        return false;
    };
    let Some(live_parent) = super::process_info::executable_of(live_parent_pid) else {
        return false;
    };
    live_parent_pid == attestation.parent_pid
        && canonical(&live_parent) == canonical(recorded_parent)
        && is_known_codex_desktop_executable(&live_parent)
}

pub(crate) fn is_known_codex_desktop_executable(path: &Path) -> bool {
    is_known_codex_desktop_executable_for(path, dirs::home_dir().as_deref())
}

/// On macOS Codex Desktop is `ChatGPT.app`, and its parent executable is
/// `Contents/MacOS/ChatGPT`. The Windows-only list here used to be the whole
/// check, so on a Mac a bridge Desktop really had spawned was reported as
/// "not started by Codex Desktop" and never counted as adopted.
fn is_known_codex_desktop_executable_for(path: &Path, home: Option<&Path>) -> bool {
    // Both the NTFS and default APFS volumes are case-insensitive.
    let normalize = |path: &Path| {
        path.to_string_lossy()
            .replace('/', "\\")
            .to_ascii_lowercase()
    };
    let normalized = normalize(path);
    let windows_install = (normalized.contains("\\windowsapps\\openai.codex_")
        || normalized.contains("\\programs\\openai\\codex\\"))
        && (normalized.ends_with("\\codex.exe") || normalized.ends_with("\\chatgpt.exe"));
    windows_install
        || (cfg!(target_os = "windows") && super::steer_repair::is_verified_copy(path))
        || is_macos_repair_copy(path)
        || crate::install_paths::macos_codex_desktop_executable_candidates(home)
            .iter()
            .any(|candidate| normalize(candidate) == normalized)
}

fn is_macos_repair_copy(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        super::macos_send_repair::is_verified_copy(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        false
    }
}

fn packaged_relay() -> Option<super::launch_manifest::RelayBinaryIdentity> {
    let expected = env!("VELLUM_BUNDLED_RELAY_SHA256");
    if expected.is_empty() {
        return None;
    }
    let relative = env!("VELLUM_BUNDLED_RELAY_RELATIVE_PATH");
    let staged = PathBuf::from(relative);
    let name = staged.file_name()?.to_owned();
    let mut candidates = if staged.is_absolute() {
        vec![staged]
    } else {
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative)]
    };
    candidates.extend(crate::install_paths::bundled_binary_candidates(&name));
    candidates
        .into_iter()
        .find(|path| {
            hex_sha256_file(path).is_ok_and(|actual| format!("sha256:{actual}") == expected)
        })
        .map(|executable| super::launch_manifest::RelayBinaryIdentity {
            executable,
            artifact_sha256: expected.into(),
        })
}

/// Official cores a launch may move to without Vellum rebuilding it: any core
/// Desktop ships, once its helpers are all beside it.
fn qualify_official_successors(
    manifest: &LaunchManifestV1,
    known: &[OfficialSuccessor],
) -> Vec<OfficialSuccessor> {
    qualify_official_successors_with(
        manifest,
        known,
        super::official_drift::successor_candidates(),
    )
}

fn qualify_official_successors_with(
    manifest: &LaunchManifestV1,
    known: &[OfficialSuccessor],
    candidates: Vec<PathBuf>,
) -> Vec<OfficialSuccessor> {
    // An approval is about bytes, not the continued existence of its source
    // path. Dropping it while Desktop cleans/unpacks a directory would also
    // forget its helper inventory and approve a partial tree on the next pass.
    let mut accepted = known
        .iter()
        .filter(|successor| successor.artifact_sha256 != manifest.official.artifact_sha256)
        .cloned()
        .collect::<Vec<OfficialSuccessor>>();
    for candidate in candidates {
        let Ok(sha256) = sha256_file(&candidate) else {
            continue;
        };
        let expected = super::official_drift::expected_helpers(manifest, &sha256);
        if !super::launch_manifest::missing_official_helpers(&candidate, &expected).is_empty() {
            continue;
        }
        if sha256 == manifest.official.artifact_sha256
            || accepted
                .iter()
                .any(|successor| successor.artifact_sha256 == sha256)
        {
            continue;
        }
        accepted.push(OfficialSuccessor {
            artifact_sha256: sha256,
            helpers: super::launch_manifest::official_helpers(&candidate),
            source: candidate,
        });
    }
    accepted
}

/// Re-checks which Official cores the current launch may move to, in place.
///
/// Desktop stages an update whenever the Store delivers one, which is never
/// when a launch is being prepared. Adding successors changes nothing about
/// what runs now, so the launch keeps its id; the next bridge Desktop starts
/// simply finds its new core already approved.
pub fn refresh_official_successors(data_root: &Path) -> Result<bool, DesktopRuntimeManagerError> {
    let path = LaunchManifestV1::path_in(data_root);
    let Some(mut manifest) = updatable_launch(&path) else {
        return Ok(false);
    };
    let successors = qualify_official_successors(&manifest, &manifest.official_successors);
    if successors == manifest.official_successors {
        return Ok(false);
    }
    manifest.official_successors = successors;
    manifest.write(&path)?;
    Ok(true)
}

/// Brings the current launch's model provider map up to date, in place.
///
/// Ticking a model republishes the catalog, and Desktop shows the model in its
/// picker straight away. The map the bridge routes `thread/start` by was only
/// written when a launch was prepared, so the new model was refused as
/// unmapped until the next Desktop restart. Which models a launch may route is
/// not part of what its id vouches for -- the providers and cores are -- so the
/// launch keeps its id, and the running bridge re-reads the map the first time
/// it is asked for a model it does not know.
///
/// A model on a provider the launch was not prepared with is left alone: that
/// still takes a new launch, which the Proxy restart provides.
pub fn refresh_model_provider_map(
    data_root: &Path,
    routes: &[Route],
    models: &[ModelRoute],
) -> Result<bool, DesktopRuntimeManagerError> {
    let path = LaunchManifestV1::path_in(data_root);
    let Some(mut manifest) = updatable_launch(&path) else {
        return Ok(false);
    };
    let model_map = TrustedModelProviderMap::from_catalog(routes, models);
    let digest = format!(
        "sha256:{:x}",
        Sha256::digest(serde_json::to_vec_pretty(&model_map)?)
    );
    if digest == manifest.model_provider_map_sha256 {
        return Ok(false);
    }
    let known_provider = |provider: &str| {
        provider == "openai"
            || manifest
                .official_provider_ids
                .iter()
                .any(|id| id == provider)
            || manifest
                .third_party_provider_ids
                .iter()
                .any(|id| id == provider)
    };
    if !model_map
        .models
        .values()
        .all(|route| known_provider(&route.provider_id))
    {
        return Ok(false);
    }
    model_map.write(&manifest.model_provider_map_path)?;
    manifest.model_provider_map_sha256 = digest;
    manifest.write(&path)?;
    Ok(true)
}

/// Makes the manifest name the Official core its live bridge actually runs,
/// once that is one of the launch's approved successors.
///
/// Everything that reads the launch afterwards -- the drift check against the
/// adopted settings, reuse when the Proxy re-arms -- compares against the
/// manifest's own core. Left on the old one, a successor that is working
/// exactly as intended would read as a superseded launch and be "repaired"
/// with the restart this exists to avoid.
pub fn roll_forward_official_successor(
    data_root: &Path,
) -> Result<bool, DesktopRuntimeManagerError> {
    let path = LaunchManifestV1::path_in(data_root);
    let Some(mut manifest) = updatable_launch(&path) else {
        return Ok(false);
    };
    let Ok(attestation) = BridgeAttestationV1::read(&manifest.attestation_path) else {
        return Ok(false);
    };
    let running = attestation.official.binary_sha256.clone();
    if !attestation.matches_launch(&manifest.launch_id)
        || !attestation.is_live()
        || attestation.fallback.is_some()
        || running == manifest.official.artifact_sha256
        || !manifest.accepts_official_successor(&running)
    {
        return Ok(false);
    }
    let Ok((official, super::official_drift::OfficialSource::Successor)) =
        super::official_drift::observe_official(&manifest)
    else {
        return Ok(false);
    };
    if official.artifact_sha256 != running {
        return Ok(false);
    }
    log::info!(
        "[Bridge] launch {} follows Desktop to Official core {}",
        manifest.launch_id,
        official.executable.display()
    );
    manifest.official_helpers = manifest
        .official_successors
        .iter()
        .find(|successor| successor.artifact_sha256 == running)
        .map(|successor| successor.helpers.clone())
        .unwrap_or_default();
    manifest.official = official;
    manifest
        .official_successors
        .retain(|successor| successor.artifact_sha256 != running);
    manifest.write(&path)?;
    Ok(true)
}

/// Points the stored settings at the Codex core Desktop actually has.
///
/// Codex Desktop updates itself by dropping a new hash-named directory under
/// `bin/` and leaving the old one in place. Nothing about that is a user
/// action, and the Official core is not a field anyone can edit — but it is a
/// stored path, so it goes stale on its own and surfaced as "configured
/// Official core does not match Desktop" on a card with no way to act on it.
///
/// Adopting is safe for the same reason the bridge's equivalent is: the
/// discovered binary is the only value that can ever be right, since it is the
/// one `desktop_identity` will keep reporting.
fn adopt_discovered_official(data_root: &Path) -> Result<(), DesktopRuntimeManagerError> {
    let Some(mut settings) = read_settings(data_root)? else {
        return Ok(());
    };
    let Ok(identity) = crate::desktop_codex::desktop_identity() else {
        return Ok(());
    };
    let discovered = PathBuf::from(&identity.binary);
    if let Ok(manifest) = LaunchManifestV1::read(&LaunchManifestV1::path_in(data_root)) {
        let Ok(sha) = sha256_file(&discovered) else {
            return Ok(());
        };
        if !super::launch_manifest::missing_official_helpers(
            &discovered,
            &super::official_drift::expected_helpers(&manifest, &sha),
        )
        .is_empty()
        {
            return Ok(());
        }
    }
    if canonical(&settings.official_codex_executable) == canonical(&discovered) {
        return Ok(());
    }
    settings.official_codex_executable = discovered;
    write_settings(data_root, &settings)
}

fn status_for_settings(
    data_root: &Path,
    settings: &DesktopRuntimeSettings,
) -> DesktopRuntimeStatus {
    let mut status = empty_status(Vec::new());
    status.official_codex_executable = Some(settings.official_codex_executable.clone());
    apply_environment_state(data_root, settings, &mut status);
    status.launch_core_drift = apply_observed_launch(data_root, settings, &mut status);
    match verify_settings(settings) {
        Ok(_) => status.bridge_prepared = true,
        Err(error) => status.blockers.push(error.to_string()),
    }
    status.restart_required = restart_would_fix(&status);
    status
}

/// Whether restarting Codex Desktop is both needed and sufficient.
///
/// The restart badge is the one thing on screen that asks the user to act, so
/// it only lights for faults a restart repairs. Lease problems are repaired by
/// re-acquiring or reported as a conflict: a restart would drop Desktop onto
/// native Codex instead. A bridge that is on this launch but still starting,
/// without its relay, standing in after a released lease, or beside an
/// incomplete Official core comes back the same from a restart, or is recycled
/// by the launch steward once idle.
fn restart_would_fix(status: &DesktopRuntimeStatus) -> bool {
    // Prepared but not what Desktop is running, or running it and dead: a
    // restart adopts it, provided the launch path is ours to hand Desktop.
    let adopt = status.bridge_prepared
        && status.environment_state == "leased"
        && (!status.bridge_observed || status.bridge_state.as_deref() == Some("failed"));
    // A launch left on a superseded core is exactly what a managed restart
    // fixes, and the only thing that fixes it: the path is adopted already,
    // so nothing changes until the child is respawned from it.
    adopt || status.launch_core_drift
}

fn apply_environment_state(
    data_root: &Path,
    settings: &DesktopRuntimeSettings,
    status: &mut DesktopRuntimeStatus,
) {
    let current = match env_lease::read_user_environment(env_lease::CODEX_CLI_PATH) {
        Ok(current) => current,
        Err(error) => {
            status.environment_state = "unreadable".into();
            status.blockers.push(error.to_string());
            return;
        }
    };
    let bridge = settings.bridge_executable.to_string_lossy();
    status.environment_state = match env_lease::EnvironmentLease::read(data_root) {
        Some(lease)
            if current.as_deref() == Some(lease.applied_value.as_str())
                && lease.applied_value.as_str() == bridge.as_ref() =>
        {
            "leased"
        }
        // Absent is not someone else's value: nothing owns the variable, and
        // re-acquiring is safe (see `acquisition_conflicts`). The running
        // launch is unaffected; only Desktop's next launch would go native.
        Some(lease) if current.is_none() && lease.applied_value.as_str() == bridge.as_ref() => {
            status.blockers.push(
                "CODEX_CLI_PATH was cleared while Vellum's bridge lease was active; Vellum restores it while the Proxy runs".into(),
            );
            "leaseValueMissing"
        }
        Some(_) => {
            status.blockers.push(
                "CODEX_CLI_PATH changed while Vellum's bridge lease was active".into(),
            );
            "foreignValue"
        }
        // Our own filename, no lease: an older Vellum build's sidecar, whether
        // or not it is the bridge this install would configure today. Calling
        // that foreign left the user with a variable nothing could clear.
        None if current.as_deref().is_some_and(|current| {
            current == bridge.as_ref() || env_lease::names_vellum_bridge(current)
        }) =>
        {
            status.blockers.push(format!(
                "a Vellum bridge remains in CODEX_CLI_PATH without an ownership lease: {}",
                current.as_deref().unwrap_or_default()
            ));
            "orphanedBridge"
        }
        None if current.is_some() => "foreignValue",
        None => "released",
    }
    .into();
}

/// Returns whether the running launch is serving a core the settings have
/// since moved off — a restart condition on its own, and one no other check
/// here can see.
fn apply_observed_launch(
    data_root: &Path,
    settings: &DesktopRuntimeSettings,
    status: &mut DesktopRuntimeStatus,
) -> bool {
    let configured_bridge = settings.bridge_executable.as_path();
    let Some((manifest, attestation)) = observed_launch(data_root) else {
        if status.environment_state == "leased" {
            status
                .blockers
                .push("no bridge attestation for a Vellum-prepared launch".into());
        }
        return false;
    };
    // A stopped previous launch is useful evidence while an armed launch waits
    // for Desktop to come back. Without the lease it is only history: do not
    // report dead PIDs as if they were still in service.
    if status.environment_state != "leased" && !attestation.is_live() {
        return false;
    }
    status.launch_id = Some(manifest.launch_id.clone());
    status.bridge_state = Some(attestation.state.as_str().to_string());
    status.bridge_pid = Some(attestation.bridge_pid);
    status.official_child_pid = attestation.official.pid;

    let adopted = adopted_by_codex_desktop(&attestation);
    // The attestation proves what the *child* is; it says nothing about which
    // bridge binary wrote it. An older sidecar still held by Codex Desktop
    // keeps refreshing this file, and reading it as "Desktop is on the
    // configured bridge" is how the screen came to claim a verified artifact
    // was live while a stale development build served every turn.
    let observed_bridge = super::process_info::executable_of(attestation.bridge_pid);
    let bridge_matches = observed_bridge
        .as_deref()
        .is_some_and(|observed| canonical(observed) == canonical(configured_bridge));
    status.bridge_observed = attestation.matches_launch(&manifest.launch_id)
        && attestation.is_live()
        && adopted
        && bridge_matches;
    status.serving = attestation.is_serving() && adopted;
    if !status.serving || !status.bridge_observed {
        status
            .blockers
            .extend(attestation.blockers_for(&manifest.launch_id));
        if !adopted {
            status
                .blockers
                .push("the running bridge was not started by Codex Desktop".into());
        }
        if !bridge_matches && attestation.is_live() {
            status.blockers.push(format!(
                "the live bridge runs from {}, not the configured App Server bridge",
                observed_bridge
                    .as_deref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "an unreadable executable".into())
            ));
        }
    }

    // Codex Desktop updates by dropping a new hash-named directory under
    // `bin/`, and `adopt_discovered_official` follows it in the stored
    // settings. The launch already running does not follow — it keeps the core
    // it spawned — and nothing else here can tell, because every other check
    // compares the settings against what Desktop reports and those two moved
    // together. The screen therefore read Live, with a held lease, while the
    // child served the previous core.
    //
    // Which would still be only stale, except Desktop's updater then cleans out
    // the directory it replaced, and the one file it cannot delete is the
    // executable this launch is holding open. The old core keeps running beside
    // helpers that no longer exist, so every tool call needing one dies inside
    // Codex with a bare "cannot find the file specified" and nothing on this
    // screen accounting for it. Observed on 2026-09-05: the live launch held
    // `bin\9ba750cce02d5e5c\codex.exe`, whose three sibling helpers had been
    // removed under it, while settings had already adopted the replacement.
    //
    // The attestation names the bytes the child really runs. They can differ
    // from the manifest's: a bridge that found its core replaced serves the one
    // Desktop ships now, and that is not a launch left behind.
    let launched = manifest.official.executable.as_path();
    let configured = settings.official_codex_executable.as_path();
    if !attestation.is_live() || canonical(launched) == canonical(configured) {
        return false;
    }
    let configured_sha256 = sha256_file(configured).ok();
    if configured_sha256.as_deref() == Some(attestation.official.binary_sha256.as_str()) {
        return false;
    }
    status.blockers.push(format!(
        "the live launch runs the Official core from {}, not the configured {}",
        launched.display(),
        configured.display()
    ));
    true
}

/// The launch whose Proxy transaction should be rebuilt, if any.
///
/// Detecting the drift was never the hard part; the hard part is that nothing
/// the user can reach fixes it. The stored path has already been corrected by
/// `adopt_discovered_official`, so there is no setting left to change. A new
/// Proxy launch transaction must be prepared before Codex can respawn onto it.
/// Vellum owns that Proxy restart; the UI keeps the subsequent Codex restart
/// explicit because it replaces the user's editor process.
///
/// So this is a repair, not a policy, and the conditions are the ones that
/// make it a repair rather than an ambush:
///
/// - `launch_core_drift` is the fault itself, and it is only ever set against
///   a live attestation, so there is a running launch to rebuild.
/// - `proxy_running` keeps a stopped Proxy stopped. Drift there is harmless;
///   the launch it describes is already on its way out.
///
/// Whether this launch has already been repaired once is deliberately not
/// asked here. That latch has to be claimed atomically against concurrent
/// status polls, so it belongs to the caller that owns the lock.
pub fn superseded_launch_repair(
    status: &DesktopRuntimeStatus,
    proxy_running: bool,
) -> Option<&str> {
    (status.launch_core_drift && proxy_running)
        .then_some(status.launch_id.as_deref())
        .flatten()
}

fn empty_status(blockers: Vec<String>) -> DesktopRuntimeStatus {
    DesktopRuntimeStatus {
        bridge_prepared: false,
        bridge_observed: false,
        serving: false,
        environment_state: "released".into(),
        restart_required: false,
        launch_id: None,
        bridge_state: None,
        bridge_pid: None,
        official_child_pid: None,
        official_codex_executable: None,
        launch_core_drift: false,
        blockers,
    }
}

fn unconfigured_status() -> DesktopRuntimeStatus {
    let mut status = empty_status(Vec::new());
    if packaged_bridge_executable().is_none() {
        status.blockers.push(format!(
            "packaged {BRIDGE_EXECUTABLE_STEM} is missing from this install"
        ));
    }
    match crate::desktop_codex::desktop_identity() {
        Ok(identity) => status.official_codex_executable = Some(PathBuf::from(identity.binary)),
        Err(error) => status.blockers.push(error.to_string()),
    }
    status
}

fn read_settings(
    data_root: &Path,
) -> Result<Option<DesktopRuntimeSettings>, DesktopRuntimeManagerError> {
    let path = data_root.join(SETTINGS_FILE);
    if !path.exists() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&std::fs::read(path)?)?))
}

/// Checks both executables and returns the Official core's SHA-256.
fn verify_settings(
    settings: &DesktopRuntimeSettings,
) -> Result<String, DesktopRuntimeManagerError> {
    for (name, path) in [
        ("official Codex", &settings.official_codex_executable),
        ("App Server bridge", &settings.bridge_executable),
    ] {
        if !path.is_absolute() || !path.is_file() {
            return Err(DesktopRuntimeManagerError::ExecutableUnavailable {
                name,
                path: path.clone(),
            });
        }
    }
    // A release knows which bridge bytes it shipped, and Codex Desktop will
    // execute whatever `CODEX_CLI_PATH` names — so the configured bridge has to
    // be that file and not merely a file with the right name.
    if let Some(expected) = bundled_bridge_sha256() {
        let actual = sha256_file(&settings.bridge_executable)?;
        if actual != expected {
            return Err(DesktopRuntimeManagerError::BridgeArtifactMismatch {
                expected: expected.to_string(),
                actual,
            });
        }
    }
    let desktop_identity = crate::desktop_codex::desktop_identity()
        .map_err(|error| DesktopRuntimeManagerError::DesktopProbe(error.to_string()))?;
    let discovered_official = PathBuf::from(&desktop_identity.binary);
    if canonical(&discovered_official) != canonical(&settings.official_codex_executable) {
        return Err(DesktopRuntimeManagerError::OfficialBinaryMismatch {
            expected: discovered_official,
            actual: settings.official_codex_executable.clone(),
        });
    }
    Ok(sha256_file(&settings.official_codex_executable)?)
}

fn hex_sha256_file(path: &Path) -> Result<String, std::io::Error> {
    sha256_file(path)
        .map(|digest| digest.trim_start_matches("sha256:").to_string())
        .map_err(std::io::Error::other)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn official_codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|path| path.join(".codex")))
        .unwrap_or_else(|| std::env::temp_dir().join(".codex"))
}

#[derive(Debug, thiserror::Error)]
pub enum DesktopRuntimeManagerError {
    #[error("{name} executable is unavailable: {}", path.display())]
    ExecutableUnavailable { name: &'static str, path: PathBuf },
    #[error("Codex Desktop's own core could not be identified: {0}")]
    DesktopProbe(String),
    #[error("configured Official core does not match Desktop: expected {}, got {}", expected.display(), actual.display())]
    OfficialBinaryMismatch { expected: PathBuf, actual: PathBuf },
    #[error("App Server bridge does not match the one this release shipped: expected {expected}, got {actual}")]
    BridgeArtifactMismatch { expected: String, actual: String },
    #[error("this Vellum build does not contain a pinned App Server bridge")]
    PackagedBridgeUnavailable,
    #[error("cannot lease the per-user CODEX_CLI_PATH: {0}")]
    EnvironmentLease(String),
    #[error(transparent)]
    LaunchManifest(#[from] super::launch_manifest::LaunchManifestError),
    #[error(transparent)]
    ModelMap(#[from] super::model_provider_map::ModelProviderMapError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::enhanced_runtime::attestation::{AttestationWriter, ChildAttestation};
    use crate::enhanced_runtime::ExecutionPlane;

    #[test]
    fn a_launch_is_the_official_core_behind_the_packaged_bridge() {
        let official = PathBuf::from("official.exe");
        let bridge = PathBuf::from("bridge.exe");
        let settings = proxy_launch_settings(official.clone(), Some(bridge.clone())).unwrap();
        assert_eq!(settings.official_codex_executable, official);
        assert_eq!(settings.bridge_executable, bridge);
        assert!(matches!(
            proxy_launch_settings(official, None),
            Err(DesktopRuntimeManagerError::PackagedBridgeUnavailable)
        ));
    }

    /// Settings written while Vellum still ran a second core name that core and
    /// an on/off switch. They load, and neither survives the next save, which
    /// leaves only what an older version needs to arm an Official-only bridge.
    #[test]
    fn settings_saved_with_a_second_core_lead_to_an_official_launch() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(SETTINGS_FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        for enabled in [true, false] {
            std::fs::write(
                &path,
                serde_json::to_vec(&serde_json::json!({
                    "bridgeOnly": false,
                    "enabled": enabled,
                    "officialCodexExecutable": "official.exe",
                    "enhancedCodexExecutable": "enhanced.exe",
                    "bridgeExecutable": "bridge.exe",
                }))
                .unwrap(),
            )
            .unwrap();
            let settings = read_settings(temp.path()).unwrap().unwrap();
            assert_eq!(
                settings.official_codex_executable,
                PathBuf::from("official.exe")
            );

            record_settings(temp.path(), &settings).unwrap();
            let stored: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(
                stored,
                serde_json::json!({
                    "bridgeOnly": true,
                    "enabled": true,
                    "officialCodexExecutable": "official.exe",
                    "enhancedCodexExecutable": "",
                    "bridgeExecutable": "bridge.exe",
                })
            );
        }
    }

    #[test]
    fn a_manifest_from_a_launch_with_a_second_core_still_reads() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = write_minimal_launch(temp.path());
        let mut stored = serde_json::to_value(&manifest).unwrap();
        stored["enhanced"] = stored["official"].clone();
        stored["enhancedCommit"] = "c".repeat(40).into();
        stored["featureProfile"] = serde_json::json!({ "qwenToolReliability": true });
        let path = LaunchManifestV1::path_in(temp.path());
        std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
        assert_eq!(LaunchManifestV1::read(&path).unwrap(), manifest);
        // Same content, but the bridge on it must not count as this launch.
        assert_eq!(recorded_launch(&path, &manifest), None);
        assert_eq!(updatable_launch(&path), None);

        manifest.write(&path).unwrap();
        assert_eq!(recorded_launch(&path, &manifest), Some(manifest));
    }

    /// Vellum 0.2.8 on a Mac: the bridge was running under ChatGPT.app with a
    /// matching launch id, and status still said it was not started by Codex
    /// Desktop.
    #[test]
    fn the_macos_chatgpt_app_is_codex_desktop() {
        let home = Path::new("/Users/someone");
        for path in [
            "/Applications/ChatGPT.app/Contents/MacOS/ChatGPT",
            "/Applications/Codex.app/Contents/MacOS/Codex",
            "/Users/someone/Applications/ChatGPT.app/Contents/MacOS/ChatGPT",
            "/Users/someone/Applications/Codex.app/Contents/MacOS/Codex",
        ] {
            assert!(
                is_known_codex_desktop_executable_for(Path::new(path), Some(home)),
                "{path}"
            );
        }
    }

    #[test]
    fn a_mac_process_that_is_not_desktop_itself_is_not_adoption() {
        let home = Path::new("/Users/someone");
        for path in [
            // Desktop's bundled CLI, and a gate runner's official core.
            "/Applications/ChatGPT.app/Contents/Resources/codex",
            "/Applications/Codex.app/Contents/Resources/codex",
            // Vellum launching the bridge is not Desktop using it.
            "/Applications/Vellum.app/Contents/MacOS/vellum-proxy-desktop",
            // A copy somewhere else is not the installed app.
            "/tmp/ChatGPT.app/Contents/MacOS/ChatGPT",
            // Another user's per-user install.
            "/Users/other/Applications/ChatGPT.app/Contents/MacOS/ChatGPT",
        ] {
            assert!(
                !is_known_codex_desktop_executable_for(Path::new(path), Some(home)),
                "{path}"
            );
        }
    }

    #[test]
    fn the_windows_desktop_installs_are_still_recognized() {
        assert!(is_known_codex_desktop_executable_for(
            Path::new(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_26.903.0.0_x64__abc\app\Codex.exe"
            ),
            None
        ));
        assert!(is_known_codex_desktop_executable_for(
            Path::new(r"C:\Users\person\AppData\Local\Programs\OpenAI\Codex\ChatGPT.exe"),
            None
        ));
        assert!(!is_known_codex_desktop_executable_for(
            Path::new(r"C:\Program Files\Vellum\vellum-proxy-desktop.exe"),
            None
        ));
    }

    #[test]
    fn desktop_launch_follows_the_proxy_without_a_second_toggle() {
        assert_eq!(desktop_launch_desire(true), DesktopLaunchDesire::Arm);
        assert_eq!(desktop_launch_desire(false), DesktopLaunchDesire::Disarm);
    }

    #[test]
    fn bridged_conversations_come_from_the_durable_runtime_binding() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(BINDING_DB_FILE);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let store = ThreadRuntimeBindingStore::open(&path).unwrap();
        store
            .insert_immutable(&crate::enhanced_runtime::ThreadRuntimeBinding::new(
                "thread-enhanced",
                ExecutionPlane::EnhancedCodex,
                "sha256:runtime",
                "qwen",
                "qwen-model",
                "thread-native",
                1,
            ))
            .unwrap();

        let bridged = bridged_conversations(temp.path());
        for raw in ["thread-enhanced", "thread-native"] {
            let key = crate::history::conversation_key_from_raw(Some(raw)).unwrap();
            assert!(bridged.contains(&key), "{raw}");
        }
    }

    #[test]
    fn successor_refresh_never_forgets_a_previously_required_helper() {
        let temp = tempfile::tempdir().unwrap();
        let mut manifest = write_minimal_launch(temp.path());
        manifest.official_helpers = vec!["codex-code-mode-host.exe".into()];
        let candidate = temp.path().join("next/codex.exe");
        std::fs::create_dir_all(candidate.parent().unwrap()).unwrap();
        std::fs::write(&candidate, "next core").unwrap();
        // A hashable executable alone cannot qualify while helpers unpack.
        assert!(
            qualify_official_successors_with(&manifest, &[], vec![candidate.clone()]).is_empty()
        );
        let host = candidate.parent().unwrap().join("codex-code-mode-host.exe");
        let extra = candidate.parent().unwrap().join("codex-extra.exe");
        std::fs::write(&host, "host").unwrap();
        std::fs::write(&extra, "extra").unwrap();
        let approved = qualify_official_successors_with(&manifest, &[], vec![candidate.clone()]);
        assert_eq!(approved.len(), 1);
        assert!(approved[0].helpers.contains(&"codex-extra.exe".into()));
        manifest.official_successors = approved.clone();
        std::fs::remove_file(extra).unwrap();
        // Neither a partial tree nor a disappearing source can erase the
        // inventory. The resolver will continue rejecting this partial copy.
        assert_eq!(
            qualify_official_successors_with(&manifest, &approved, vec![candidate]),
            approved
        );
        assert_eq!(
            qualify_official_successors_with(&manifest, &approved, Vec::new()),
            approved
        );
    }

    #[test]
    fn helper_inventory_survives_official_cleanup_and_searches_the_resources_folder() {
        let temp = tempfile::tempdir().unwrap();
        let official = temp.path().join("official/codex.exe");
        let replacement = temp.path().join("replacement/codex.exe");
        for core in [&official, &replacement] {
            std::fs::create_dir_all(core.parent().unwrap().join("resources")).unwrap();
            std::fs::write(core, "core").unwrap();
        }
        let helper_of = |core: &Path| {
            core.parent()
                .unwrap()
                .join("resources/codex-code-mode-host.exe")
        };
        std::fs::write(helper_of(&official), "host").unwrap();
        std::fs::write(helper_of(&replacement), "host").unwrap();
        let inventory = super::super::launch_manifest::official_helpers(&official);
        assert_eq!(inventory, vec!["codex-code-mode-host.exe".to_string()]);
        std::fs::remove_file(helper_of(&official)).unwrap();
        // The cleaned tree cannot erase the recorded requirement, nor can it
        // produce a false warning for a tree that has the helper.
        assert_eq!(
            super::super::launch_manifest::missing_official_helpers(&official, &inventory),
            inventory
        );
        assert!(
            super::super::launch_manifest::missing_official_helpers(&replacement, &inventory)
                .is_empty()
        );
    }

    /// The stored bridge path goes stale on its own: every build stages a new
    /// sidecar under a new hash-named file. Arming replaces it, whatever was
    /// stored.
    #[test]
    fn a_stale_bridge_path_is_replaced_by_the_one_being_armed() {
        let temp = tempfile::tempdir().unwrap();
        let settings = |bridge: &str| DesktopRuntimeSettings {
            official_codex_executable: temp.path().join("official.exe"),
            bridge_executable: temp.path().join(bridge),
        };
        record_settings(temp.path(), &settings("bridge-of-an-older-build.exe")).unwrap();
        record_settings(temp.path(), &settings("bridge.exe")).unwrap();
        assert_eq!(
            read_settings(temp.path())
                .unwrap()
                .unwrap()
                .bridge_executable,
            temp.path().join("bridge.exe")
        );
    }

    #[test]
    fn a_stopped_proxy_releases_the_launch_lease_and_keeps_the_settings() {
        let temp = tempfile::tempdir().unwrap();
        let settings = DesktopRuntimeSettings {
            official_codex_executable: temp.path().join("official.exe"),
            bridge_executable: temp.path().join("bridge.exe"),
        };
        write_settings(temp.path(), &settings).unwrap();

        let bridge = settings.bridge_executable.to_string_lossy().into_owned();
        env_lease::acquire(temp.path(), &bridge, "launch-1").unwrap();
        assert_eq!(
            env_lease::read_user_environment(env_lease::CODEX_CLI_PATH).unwrap(),
            Some(bridge)
        );

        let launch = sync_desktop_launch(temp.path(), &[], &[], false).unwrap();
        assert!(launch.is_none());
        assert_eq!(
            env_lease::read_user_environment(env_lease::CODEX_CLI_PATH).unwrap(),
            None
        );
        assert!(env_lease::EnvironmentLease::read(temp.path()).is_none());
        assert!(read_settings(temp.path()).unwrap().is_some());
    }

    #[test]
    fn missing_configuration_is_not_serving_and_asks_for_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let status = desktop_runtime_status(temp.path());
        assert!(!status.bridge_prepared);
        assert!(!status.serving);
        assert!(!status.restart_required);
    }

    #[test]
    fn restart_is_asked_for_only_when_a_restart_would_change_something() {
        let mut status = empty_status(Vec::new());
        status.environment_state = "leased".into();
        assert!(
            !restart_would_fix(&status),
            "nothing verified to restart onto"
        );
        status.bridge_prepared = true;
        assert!(restart_would_fix(&status), "armed but not yet adopted");

        for (state, serving) in [
            ("ready", true),
            // The child is still answering `initialize`.
            ("starting", false),
            // Without its relay, standing in after a released lease, or beside
            // an incomplete core, the bridge is still the one a restart brings.
            ("ready", false),
        ] {
            status.bridge_observed = true;
            status.bridge_state = Some(state.into());
            status.serving = serving;
            assert!(!restart_would_fix(&status), "{state} serving={serving}");
        }
        status.bridge_state = Some("failed".into());
        assert!(restart_would_fix(&status), "adopted, but its core is gone");
        status.bridge_state = Some("ready".into());

        // A live bridge whose lease value was cleared underneath it is
        // repaired by re-acquiring the lease, not by restarting Codex.
        status.environment_state = "leaseValueMissing".into();
        assert!(!restart_would_fix(&status));
        status.bridge_observed = false;
        for lost in ["leaseValueMissing", "foreignValue", "released"] {
            status.environment_state = lost.into();
            assert!(
                !restart_would_fix(&status),
                "{lost}: a restart now would start native Codex"
            );
        }

        status.launch_core_drift = true;
        assert!(restart_would_fix(&status));
    }

    #[test]
    fn the_ui_status_carries_the_restart_verdict() {
        let mut status = empty_status(vec!["why".into()]);
        status.restart_required = true;
        status.bridge_pid = Some(7);
        assert_eq!(
            serde_json::to_value(DesktopBridgeStatus::from(status)).unwrap(),
            serde_json::json!({
                "restartRequired": true,
                "serving": false,
                "bridgeState": null,
                "bridgePid": 7,
                "officialChildPid": null,
                "officialCodexExecutable": null,
                "blockers": ["why"],
            })
        );
    }

    /// A same-named impostor next to the executable must not win.
    ///
    /// This is the shape that shipped: the installer put the workspace's own
    /// build of `vellum-codex-app-server.exe` beside the executable and the
    /// staged one under `binaries/`, and the resolver took the sibling because
    /// it looked there first. `verify_settings` then refused it, and arming
    /// reported a hash mismatch between two numbers, naming neither file.
    #[test]
    fn the_packaged_bridge_is_chosen_by_its_bytes_not_its_position() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path();
        let name = "vellum-codex-app-server.exe";
        std::fs::write(directory.join(name), b"a different compilation").unwrap();
        std::fs::create_dir_all(directory.join("binaries")).unwrap();
        let shipped = directory.join("binaries").join(name);
        std::fs::write(&shipped, b"the bytes this release recorded").unwrap();

        let expected = format!("sha256:{}", hex_sha256_file(&shipped).unwrap());
        let candidates =
            crate::install_paths::binary_candidates_in(directory, std::ffi::OsStr::new(name));

        let chosen = candidates
            .iter()
            .find(|candidate| {
                candidate.is_file()
                    && hex_sha256_file(candidate)
                        .is_ok_and(|digest| format!("sha256:{digest}") == expected)
            })
            .expect("the recorded bytes must be found wherever they sit");
        assert_eq!(chosen, &shipped, "position must not decide identity");

        // And the sibling, which position would have chosen, is exactly the one
        // `verify_settings` would have rejected.
        let sibling = format!("sha256:{}", hex_sha256_file(&candidates[0]).unwrap());
        assert_ne!(sibling, expected);
    }

    #[test]
    fn a_recorded_sidecar_hash_is_well_formed_and_matches_the_staged_file() {
        let Some(recorded) = bundled_bridge_sha256() else {
            // A plain `cargo build` stages no sidecar; the release build does.
            return;
        };
        assert!(recorded.starts_with("sha256:"));
        assert_eq!(recorded.len(), "sha256:".len() + 64);
        if let Some(packaged) = packaged_bridge_executable() {
            assert_eq!(sha256_file(&packaged).unwrap(), recorded);
        }
    }

    /// A verified artifact used to be enough to print "Ready" while Desktop
    /// kept running its own Codex.
    #[test]
    fn a_verified_artifact_alone_is_never_serving() {
        let temp = tempfile::tempdir().unwrap();
        let mut status = empty_status(Vec::new());
        status.environment_state = "leased".into();
        let settings = settings_for_launch(None, temp.path(), binary_of_this_process());
        apply_observed_launch(temp.path(), &settings, &mut status);
        assert!(!status.serving);
        assert!(status
            .blockers
            .iter()
            .any(|blocker| blocker.contains("no bridge attestation")));
    }

    #[test]
    fn a_bridge_not_started_by_desktop_is_reported_as_not_observed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let manifest = write_minimal_launch(root);

        // The attestation names this process as the bridge, so pointing the
        // configured bridge at this executable isolates the adoption check.
        let mut status = empty_status(Vec::new());
        let settings = settings_for_launch(Some(&manifest), root, binary_of_this_process());
        apply_observed_launch(root, &settings, &mut status);
        // The test harness, not Codex Desktop, is this process's parent.
        assert!(!status.serving);
        assert!(!status.bridge_observed);
        assert_eq!(status.launch_id.as_deref(), Some("launch-1"));
        assert!(status
            .blockers
            .iter()
            .any(|blocker| blocker.contains("was not started by Codex Desktop")));

        let mut stale = BridgeAttestationV1::read(&manifest.attestation_path).unwrap();
        stale.bridge_pid = 0;
        stale.write(&manifest.attestation_path).unwrap();
        let mut released = empty_status(Vec::new());
        apply_observed_launch(root, &settings, &mut released);
        assert!(released.launch_id.is_none());
        assert!(released.bridge_pid.is_none());
        assert!(released.blockers.is_empty());
    }

    /// The screen once said "verified artifact" and "running on the Vellum
    /// bridge" at the same time as "launch configuration is inconsistent",
    /// because a development sidecar from an older build was still the process
    /// Codex Desktop held. A live bridge that is not the configured bridge is
    /// evidence against adoption, not for it.
    #[test]
    fn a_live_bridge_from_another_build_is_not_the_configured_one() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let manifest = write_minimal_launch(root);
        let other_bridge = root.join("vellum-codex-app-server-old.exe");
        std::fs::write(&other_bridge, b"old").unwrap();

        let mut status = empty_status(Vec::new());
        let settings = settings_for_launch(Some(&manifest), root, other_bridge);
        apply_observed_launch(root, &settings, &mut status);
        assert!(!status.bridge_observed);
        assert!(status
            .blockers
            .iter()
            .any(|blocker| blocker.contains("not the configured App Server bridge")));
    }

    /// One prepared launch with a live attestation, so the observation tests
    /// can each vary a single fact about it.
    /// Reusing a launch id is only sound while the id still describes what is
    /// running. Every field the manifest carries has to be able to veto reuse.
    #[test]
    fn launch_content_equality_notices_every_field_that_matters() {
        let root = tempfile::tempdir().unwrap();
        let base = write_minimal_launch(root.path());

        // Identity is what reuse preserves, so it must not count as content.
        let mut renamed = base.clone();
        renamed.launch_id = "launch-2".into();
        renamed.created_at = base.created_at + 99;
        assert!(same_launch_content(&base, &renamed));

        // A different core is a different launch, even byte-for-byte identical
        // in every other respect.
        let mut swapped = base.clone();
        swapped.official.artifact_sha256 = "sha256:something-else".into();
        assert!(!same_launch_content(&base, &swapped));

        for mutate in [
            (|m: &mut LaunchManifestV1| m.schema_version += 1) as fn(&mut LaunchManifestV1),
            |m| m.official.runtime_digest = "sha256:other".into(),
            |m| m.official.codex_home = PathBuf::from("elsewhere"),
            |m| m.model_provider_map_sha256 = "sha256:other".into(),
            |m| m.model_provider_map_path = PathBuf::from("elsewhere"),
            |m| m.binding_db = PathBuf::from("elsewhere"),
            |m| m.official_provider_ids.push("extra".into()),
            |m| m.third_party_provider_ids.push("extra".into()),
            |m| m.official_helpers.push("extra.exe".into()),
            |m| m.attestation_path = PathBuf::from("elsewhere"),
            |m| m.qualification_journal_path = PathBuf::from("elsewhere"),
        ] {
            let mut changed = base.clone();
            mutate(&mut changed);
            assert!(
                !same_launch_content(&base, &changed),
                "a changed field was treated as the same launch: {changed:?}"
            );
        }
    }

    /// 2026-09-05: Codex Desktop updated itself while a Vellum launch was
    /// running. `adopt_discovered_official` moved the stored path to the new
    /// `bin\27d6a192e9c98618\codex.exe`, the live children stayed on
    /// `bin\9ba750cce02d5e5c\codex.exe`, and every check here compared settings
    /// against what Desktop reported — which had moved too. So the screen said
    /// Live with `restart_required` false while Desktop's updater stripped the
    /// three sibling helpers out of the directory the running core still held
    /// open, and every tool call died inside Codex with "cannot find the file
    /// specified". Only the launch manifest knew, and nobody read it.
    #[test]
    fn a_launch_left_on_a_superseded_core_asks_for_the_restart_that_fixes_it() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = write_minimal_launch(temp.path());
        let adopted = temp.path().join("official-after-desktop-update.exe");
        std::fs::write(&adopted, b"the replacement Desktop now reports").unwrap();
        let settings = DesktopRuntimeSettings {
            official_codex_executable: adopted.clone(),
            bridge_executable: binary_of_this_process(),
        };

        let mut status = empty_status(Vec::new());
        assert!(apply_observed_launch(temp.path(), &settings, &mut status));
        assert!(
            status.blockers.iter().any(|blocker| {
                blocker.contains("Official core from")
                    && blocker.contains("official-after-desktop-update.exe")
            }),
            "the blocker must name both cores: {:?}",
            status.blockers
        );

        // The same launch against the path it was actually started from is the
        // ordinary case and must stay quiet — this runs on every status read.
        let settled = DesktopRuntimeSettings {
            official_codex_executable: manifest.official.executable.clone(),
            ..settings
        };
        let mut status = empty_status(Vec::new());
        assert!(!apply_observed_launch(temp.path(), &settled, &mut status));
        assert!(
            !status
                .blockers
                .iter()
                .any(|blocker| blocker.contains("the live launch runs")),
            "unexpected drift blocker: {:?}",
            status.blockers
        );

        // A bridge that found its core replaced and already serves the one
        // Desktop ships now has nothing left for a restart to fix.
        let mut attestation = BridgeAttestationV1::read(&manifest.attestation_path).unwrap();
        attestation.official.binary_sha256 = sha256_file(&adopted).unwrap();
        attestation.fallback = Some("officialDrift".into());
        attestation.write(&manifest.attestation_path).unwrap();
        let followed = DesktopRuntimeSettings {
            official_codex_executable: adopted,
            ..settled
        };
        assert!(!apply_observed_launch(
            temp.path(),
            &followed,
            &mut empty_status(Vec::new())
        ));
    }

    /// The repair is what makes the drift worth detecting, so the conditions
    /// that withhold it are the ones worth pinning: a stopped Proxy must not be
    /// repaired at all — the managed restart it would run disarms, so
    /// "repairing" there means stopping Codex Desktop and bringing it back
    /// without the bridge.
    #[test]
    fn a_superseded_launch_is_repaired_only_where_a_restart_would_repair_it() {
        let mut drifted = empty_status(Vec::new());
        drifted.launch_core_drift = true;
        drifted.launch_id = Some("01LAUNCH".into());

        assert_eq!(superseded_launch_repair(&drifted, true), Some("01LAUNCH"));
        assert_eq!(
            superseded_launch_repair(&drifted, false),
            None,
            "a stopped Proxy has no armed launch to rebuild"
        );

        let settled = DesktopRuntimeStatus {
            launch_core_drift: false,
            ..drifted.clone()
        };
        assert_eq!(
            superseded_launch_repair(&settled, true),
            None,
            "every status read passes through here; only the fault may fire"
        );

        let unidentified = DesktopRuntimeStatus {
            launch_id: None,
            ..drifted
        };
        assert_eq!(
            superseded_launch_repair(&unidentified, true),
            None,
            "without a launch id there is nothing to spend the one attempt on"
        );
    }

    /// Settings that agree with the launch under test, so a case about
    /// something else never trips the superseded-core check.
    fn route(id: &str, kind: &str) -> Route {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "name": id,
            "baseUrl": "https://example.invalid/v1",
            "model": "m",
            "wire": "responses",
            "isCurrent": false,
            "serverSideResume": true,
            "streaming": true,
            "reasoning": true,
            "providerKind": kind,
        }))
        .expect("route fixture")
    }

    /// A launch without third-party routes is armed like any other. Refusing
    /// to arm it left users with only Official accounts on a greyed-out send
    /// button once the signed-in account ran out, because nothing pointed
    /// Desktop at the backend relay.
    #[test]
    fn a_launch_always_serves_the_official_provider() {
        let official = route("openai-official", "official");
        let qwen = route("qwen", "openAiCompatible");
        for (routes, third_party) in [
            (vec![], vec![]),
            (vec![official.clone()], vec![]),
            (vec![official, qwen.clone()], vec!["qwen".to_string()]),
            (vec![qwen], vec!["qwen".to_string()]),
        ] {
            let providers = launch_providers(&routes);
            assert_eq!(
                providers.official_ids.into_iter().collect::<Vec<_>>(),
                vec!["openai-official".to_string()]
            );
            assert_eq!(
                providers.third_party_ids.into_iter().collect::<Vec<_>>(),
                third_party
            );
        }
    }

    fn settings_for_launch(
        manifest: Option<&LaunchManifestV1>,
        root: &Path,
        bridge: PathBuf,
    ) -> DesktopRuntimeSettings {
        DesktopRuntimeSettings {
            official_codex_executable: manifest.map_or_else(
                || root.join("official.exe"),
                |m| m.official.executable.clone(),
            ),
            bridge_executable: bridge,
        }
    }

    fn model_route(route_id: &str, model: &str) -> ModelRoute {
        serde_json::from_value(serde_json::json!({
            "catalogId": crate::catalog::stable_catalog_id(route_id, model),
            "displayName": model,
            "routeId": route_id,
            "upstreamModel": model,
            "contextWindow": null,
            "wire": "chat",
            "reasoning": false,
            "streaming": true,
        }))
        .expect("model route fixture")
    }

    /// A model ticked while Desktop runs is in its picker at once; the launch
    /// must be able to route it without a new launch id (and so a restart).
    #[test]
    fn ticking_a_model_updates_the_current_launch_map_in_place() {
        let temp = tempfile::tempdir().unwrap();
        let before = write_minimal_launch(temp.path());
        let routes = [route("qwen", "openAiCompatible")];
        let models = [
            model_route("qwen", "qwen"),
            model_route("qwen", "qwen-fast"),
        ];

        assert!(refresh_model_provider_map(temp.path(), &routes, &models).unwrap());

        let after = LaunchManifestV1::read(&LaunchManifestV1::path_in(temp.path())).unwrap();
        assert_eq!(after.launch_id, before.launch_id);
        assert_ne!(
            after.model_provider_map_sha256,
            before.model_provider_map_sha256
        );
        after
            .verify_on_disk()
            .expect("map and digest move together");
        let map = TrustedModelProviderMap::read(&after.model_provider_map_path).unwrap();
        let fast = crate::catalog::stable_catalog_id("qwen", "qwen-fast");
        assert_eq!(map.resolve(&fast).unwrap().provider_id, "qwen");
        assert!(
            !refresh_model_provider_map(temp.path(), &routes, &models).unwrap(),
            "an unchanged map is not rewritten"
        );
    }

    #[test]
    fn a_model_on_a_provider_the_launch_never_had_waits_for_a_new_launch() {
        let temp = tempfile::tempdir().unwrap();
        let before = write_minimal_launch(temp.path());
        let routes = [route("other", "openAiCompatible")];
        let models = [model_route("other", "m")];

        assert!(!refresh_model_provider_map(temp.path(), &routes, &models).unwrap());

        let after = LaunchManifestV1::read(&LaunchManifestV1::path_in(temp.path())).unwrap();
        assert_eq!(
            after.model_provider_map_sha256,
            before.model_provider_map_sha256
        );
    }

    fn write_minimal_launch(root: &Path) -> LaunchManifestV1 {
        let official = root.join("official.exe");
        let map = root.join("model-provider-map.json");
        std::fs::write(&official, b"official").unwrap();
        std::fs::write(&map, b"{}").unwrap();
        let manifest = LaunchManifestV1 {
            schema_version: LAUNCH_MANIFEST_SCHEMA_VERSION,
            launch_id: "launch-1".into(),
            created_at: 1,
            official: RuntimeBinaryIdentity {
                artifact_sha256: sha256_file(&official).unwrap(),
                executable: official,
                runtime_digest: "sha256:official".into(),
                codex_home: root.join("official-home"),
            },
            model_provider_map_sha256: sha256_file(&map).unwrap(),
            model_provider_map_path: map,
            binding_db: root.join("bindings.sqlite3"),
            official_provider_ids: vec!["openai-official".into()],
            third_party_provider_ids: vec!["qwen".into()],
            attestation_path: root.join(ATTESTATION_FILE),
            qualification_journal_path: root.join(QUALIFICATION_JOURNAL_FILE),
            relay: None,
            official_successors: Vec::new(),
            official_helpers: Vec::new(),
        };
        manifest.write(&LaunchManifestV1::path_in(root)).unwrap();

        let mut writer = AttestationWriter::new(
            manifest.attestation_path.clone(),
            manifest.launch_id.clone(),
            manifest.model_provider_map_sha256.clone(),
            manifest.binding_db.clone(),
            ChildAttestation {
                binary_sha256: manifest.official.artifact_sha256.clone(),
                runtime_digest: manifest.official.runtime_digest.clone(),
                ..ChildAttestation::default()
            },
        );
        writer.mark_initialized();
        writer.flush().unwrap();
        manifest
    }

    fn binary_of_this_process() -> PathBuf {
        std::env::current_exe().unwrap()
    }
}
