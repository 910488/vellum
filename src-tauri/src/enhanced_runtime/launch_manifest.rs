//! The credential-free launch manifest Vellum writes and the bridge reads.
//!
//! Before this file existed the bridge was configured through a dozen
//! `VELLUM_*` environment variables, which only survive if the process that
//! starts Codex Desktop also happens to be Vellum. Codex Desktop starts
//! `CODEX_CLI_PATH` on its own schedule, so the bridge has to be able to
//! configure itself from disk. The manifest is that file: identity only, no
//! credentials, replaced atomically, and stamped with a launch id so an
//! attestation can be matched to the launch that produced it.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::atomic::write_atomic;

pub const LAUNCH_MANIFEST_SCHEMA_VERSION: u32 = 1;
/// Test override. Production Desktop launches never set it.
pub const LAUNCH_MANIFEST_ENV: &str = "VELLUM_CODEX_LAUNCH_MANIFEST";
const LAUNCH_MANIFEST_FILE: &str = "enhanced-runtime/launch-manifest.json";
pub const ATTESTATION_FILE: &str = "enhanced-runtime/bridge-attestation.json";
pub const QUALIFICATION_JOURNAL_FILE: &str = "enhanced-runtime/qualification-journal.jsonl";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeBinaryIdentity {
    pub executable: PathBuf,
    /// `sha256:<hex>` of the executable at the moment Vellum verified it.
    pub artifact_sha256: String,
    /// Runtime digest recorded in durable thread bindings.
    pub runtime_digest: String,
    pub codex_home: PathBuf,
}

impl RuntimeBinaryIdentity {
    pub fn verify_on_disk(&self, name: &'static str) -> Result<(), LaunchManifestError> {
        let actual = sha256_file(&self.executable)?;
        if actual != self.artifact_sha256 {
            return Err(LaunchManifestError::ArtifactMismatch {
                name,
                expected: self.artifact_sha256.clone(),
                actual,
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchManifestV1 {
    pub schema_version: u32,
    pub launch_id: String,
    pub created_at: i64,
    pub official: RuntimeBinaryIdentity,
    pub model_provider_map_path: PathBuf,
    pub model_provider_map_sha256: String,
    pub binding_db: PathBuf,
    pub official_provider_ids: Vec<String>,
    pub third_party_provider_ids: Vec<String>,
    pub attestation_path: PathBuf,
    pub qualification_journal_path: PathBuf,
    #[serde(default)]
    pub relay: Option<RelayBinaryIdentity>,
    /// Official cores this launch may run in place of `official`.
    ///
    /// Codex Desktop stages its next version long before it restarts into it,
    /// and the restarted Desktop starts the bridge from a core in a directory
    /// this manifest never named. Without this list the bridge could only
    /// serve that core as a fallback and wait for Vellum to rebuild the launch.
    /// Each entry is a core Vellum already inventoried, so the bridge can take
    /// it on its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub official_successors: Vec<OfficialSuccessor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// Helper basenames observed when the pinned Official core was prepared.
    /// Keep these even after Desktop removes files from the old directory.
    pub official_helpers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficialSuccessor {
    /// `sha256:<hex>`. Desktop copies its core byte for byte into
    /// `bin\<hash>\`, so the staged file and the one it runs share this.
    pub artifact_sha256: String,
    /// Where Vellum found it. Informational: the bridge matches by hash.
    pub source: PathBuf,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub helpers: Vec<String>,
}

/// Helpers are reachable beside the core or in its sibling resources folder.
pub fn official_helpers(executable: &Path) -> Vec<String> {
    let Some(dir) = executable.parent() else {
        return Vec::new();
    };
    let mut helpers = std::collections::BTreeSet::new();
    for folder in [dir.to_path_buf(), dir.join("resources")] {
        if let Ok(entries) = std::fs::read_dir(folder) {
            for entry in entries.flatten().filter(|entry| entry.path().is_file()) {
                let name = entry.file_name().to_string_lossy().into_owned();
                let lower = name.to_ascii_lowercase();
                if lower.ends_with(".exe") && lower != "codex.exe" {
                    helpers.insert(name);
                }
            }
        }
    }
    helpers.into_iter().collect()
}

pub fn missing_official_helpers(executable: &Path, expected: &[String]) -> Vec<String> {
    let Some(dir) = executable.parent() else {
        return expected.to_vec();
    };
    expected
        .iter()
        .filter(|name| !dir.join(name).is_file() && !dir.join("resources").join(name).is_file())
        .cloned()
        .collect()
}

impl LaunchManifestV1 {
    pub fn accepts_official_successor(&self, sha256: &str) -> bool {
        self.official_successors
            .iter()
            .any(|successor| successor.artifact_sha256 == sha256)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayBinaryIdentity {
    pub executable: PathBuf,
    pub artifact_sha256: String,
}

impl LaunchManifestV1 {
    pub fn providers(&self) -> super::TrustedProviderSet {
        super::TrustedProviderSet::new(
            self.official_provider_ids
                .iter()
                .chain(&self.third_party_provider_ids)
                .cloned()
                .collect(),
        )
    }

    /// Where the bridge looks when Codex Desktop starts it with none of our
    /// environment. `LAUNCH_MANIFEST_ENV` overrides it for tests.
    pub fn default_path() -> PathBuf {
        std::env::var_os(LAUNCH_MANIFEST_ENV)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::state::app_data_dir().join(LAUNCH_MANIFEST_FILE))
    }

    pub fn path_in(data_root: &Path) -> PathBuf {
        data_root.join(LAUNCH_MANIFEST_FILE)
    }

    pub fn read(path: &Path) -> Result<Self, LaunchManifestError> {
        let bytes = std::fs::read(path).map_err(|error| LaunchManifestError::Read {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        let manifest = serde_json::from_slice::<Self>(&bytes)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Whether the manifest at `path` was written by a version that could put a
    /// second core behind the bridge. Every such manifest carries a
    /// `featureProfile`, and a bridge started from it requires that field.
    pub fn is_earlier_format(path: &Path) -> bool {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|manifest| manifest.get("featureProfile").is_some())
    }

    pub fn write(&self, path: &Path) -> Result<(), LaunchManifestError> {
        self.validate()?;
        write_atomic(path, &serde_json::to_vec_pretty(self)?).map_err(|error| {
            LaunchManifestError::Write {
                path: path.to_path_buf(),
                message: error.to_string(),
            }
        })
    }

    pub fn validate(&self) -> Result<(), LaunchManifestError> {
        if self.schema_version != LAUNCH_MANIFEST_SCHEMA_VERSION {
            return Err(LaunchManifestError::UnsupportedSchema(self.schema_version));
        }
        if self.launch_id.trim().is_empty() {
            return Err(LaunchManifestError::Incomplete("launchId"));
        }
        if self.official_provider_ids.is_empty() {
            return Err(LaunchManifestError::Incomplete("officialProviderIds"));
        }
        let identity = &self.official;
        if !identity.executable.is_absolute() {
            return Err(LaunchManifestError::RelativePath(
                identity.executable.clone(),
            ));
        }
        if !identity.codex_home.is_absolute() {
            return Err(LaunchManifestError::RelativePath(
                identity.codex_home.clone(),
            ));
        }
        if !identity.artifact_sha256.starts_with("sha256:")
            || identity.runtime_digest.trim().is_empty()
        {
            return Err(LaunchManifestError::Incomplete("runtime identity"));
        }
        if self
            .official_successors
            .iter()
            .any(|successor| !successor.artifact_sha256.starts_with("sha256:"))
        {
            return Err(LaunchManifestError::Incomplete(
                "official successor identity",
            ));
        }
        self.assert_credential_free()?;
        Ok(())
    }

    /// The manifest lives at a predictable path in the user profile, so it must
    /// never become a place a credential can end up by accident.
    pub fn assert_credential_free(&self) -> Result<(), LaunchManifestError> {
        let value = serde_json::to_value(self)?;
        let mut offending = None;
        walk_keys(&value, &mut |key| {
            if offending.is_none() && field_name_is_forbidden(key) {
                offending = Some(key.to_string());
            }
        });
        match offending {
            Some(key) => Err(LaunchManifestError::CredentialField(key)),
            None => Ok(()),
        }
    }

    /// Every file [`Self::verify_on_disk`] hashes.
    pub fn verified_artifacts(&self) -> impl Iterator<Item = &Path> {
        self.relay
            .iter()
            .map(|relay| relay.executable.as_path())
            .chain(std::iter::once(self.official.executable.as_path()))
            .chain(std::iter::once(self.model_provider_map_path.as_path()))
    }

    /// Recomputes the binary hashes and the model map hash from disk.
    pub fn verify_on_disk(&self) -> Result<(), LaunchManifestError> {
        prime_digests(self.verified_artifacts());
        if let Some(relay) = &self.relay {
            let actual = sha256_file(&relay.executable)?;
            if !relay.executable.is_absolute() || actual != relay.artifact_sha256 {
                return Err(LaunchManifestError::ArtifactMismatch {
                    name: "relay",
                    expected: relay.artifact_sha256.clone(),
                    actual,
                });
            }
        }
        self.official.verify_on_disk("official")?;
        let map = sha256_file(&self.model_provider_map_path)?;
        if map != self.model_provider_map_sha256 {
            return Err(LaunchManifestError::ArtifactMismatch {
                name: "model provider map",
                expected: self.model_provider_map_sha256.clone(),
                actual: map,
            });
        }
        Ok(())
    }
}

const FORBIDDEN_FIELD_NAMES: &[&str] = &[
    "api_key",
    "api-key",
    "apikey",
    "authorization",
    "auth",
    "cookie",
    "prompt",
    "raw_prompt",
    "raw_tool_output",
    "tool_output",
    "user_text",
    "reasoning",
    "encrypted_content",
    "patch",
    "raw_patch",
];

fn field_name_is_forbidden(name: &str) -> bool {
    let normalized = normalize_field_name(name);
    FORBIDDEN_FIELD_NAMES
        .iter()
        .any(|forbidden| normalized.contains(forbidden))
}

/// The forbidden list is written in snake_case, but the wire format is
/// camelCase — so `toolOutput` has to normalize to `tool_output` or the guard
/// only catches the spelling nobody sends.
fn normalize_field_name(name: &str) -> String {
    let characters = name.trim().replace('-', "_").chars().collect::<Vec<_>>();
    let mut normalized = String::with_capacity(characters.len() + 4);
    for (index, character) in characters.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|index| characters.get(index));
        let next = characters.get(index + 1);
        let starts_word = character.is_ascii_uppercase()
            && previous.is_some_and(|previous| {
                previous.is_ascii_lowercase()
                    || previous.is_ascii_digit()
                    || (previous.is_ascii_uppercase() && next.is_some_and(char::is_ascii_lowercase))
            });
        if starts_word && !normalized.ends_with('_') {
            normalized.push('_');
        }
        normalized.push(character.to_ascii_lowercase());
    }
    normalized
}

fn walk_keys(value: &Value, visit: &mut impl FnMut(&str)) {
    match value {
        Value::Object(map) => {
            for (key, nested) in map {
                visit(key);
                walk_keys(nested, visit);
            }
        }
        Value::Array(items) => {
            for nested in items {
                walk_keys(nested, visit);
            }
        }
        _ => {}
    }
}

#[derive(Clone)]
struct DigestCacheEntry {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    digest: String,
    checked_at: Instant,
}

static DIGEST_CACHE: OnceLock<Mutex<Vec<DigestCacheEntry>>> = OnceLock::new();

// Coarse filesystems can assign one mtime to consecutive same-size writes.
// Only reuse hashes computed outside that timestamp's possible write window.
const DIGEST_MTIME_SETTLE_TIME: Duration = Duration::from_secs(2);

fn digest_metadata_is_settled(modified: Option<SystemTime>, now: SystemTime) -> bool {
    modified
        .and_then(|modified| now.duration_since(modified).ok())
        .is_some_and(|age| age > DIGEST_MTIME_SETTLE_TIME)
}

/// Hashes these files on parallel threads, so the checks that follow find
/// each digest already computed instead of reading ~1 GB of executables one
/// file after another before the first core can start. It decides nothing:
/// every check still compares its own digest, and a file that is missing,
/// unreadable or too freshly written to cache is simply hashed again there.
pub fn prime_digests<'a>(paths: impl IntoIterator<Item = &'a Path>) {
    let mut paths = paths.into_iter().collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    if paths.len() < 2 {
        return;
    }
    std::thread::scope(|scope| {
        for path in paths {
            scope.spawn(move || {
                let _ = sha256_file(path);
            });
        }
    });
}

pub fn sha256_file(path: &Path) -> Result<String, LaunchManifestError> {
    let metadata = std::fs::metadata(path).map_err(|error| LaunchManifestError::Read {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let modified = metadata.modified().ok();
    // Decide before reading: a slow hash must not make a racy observation
    // eligible for caching merely because the timestamp aged during the read.
    let cacheable = digest_metadata_is_settled(modified, SystemTime::now());
    let cache = DIGEST_CACHE.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(entries) = cache.lock() {
        if let Some(entry) = entries.iter().find(|entry| {
            cacheable
                && entry.path == canonical
                && entry.len == metadata.len()
                && entry.modified == modified
                && entry.checked_at.elapsed() <= Duration::from_secs(300)
        }) {
            return Ok(entry.digest.clone());
        }
    }

    let version = cacheable
        .then(|| super::artifact_digests::version(path, metadata.len(), modified))
        .flatten();
    let digest = match version
        .as_ref()
        .and_then(|version| super::artifact_digests::recall(&canonical, version))
    {
        Some(digest) => digest,
        None => {
            let digest = hash_file(path)?;
            if let Some(version) = version {
                super::artifact_digests::remember(&canonical, path, version, &digest);
            }
            digest
        }
    };
    if let Ok(mut entries) = cache.lock() {
        entries.retain(|entry| entry.path != canonical);
        if cacheable {
            entries.push(DigestCacheEntry {
                path: canonical,
                len: metadata.len(),
                modified,
                digest: digest.clone(),
                checked_at: Instant::now(),
            });
        }
        if entries.len() > 16 {
            entries.remove(0);
        }
    }
    Ok(digest)
}

fn hash_file(path: &Path) -> Result<String, LaunchManifestError> {
    let mut file = std::fs::File::open(path).map_err(|error| LaunchManifestError::Read {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 256 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|error| LaunchManifestError::Read {
                path: path.to_path_buf(),
                message: error.to_string(),
            })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(format!("sha256:{}", hex::encode(hasher.finalize())))
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchManifestError {
    #[error("unsupported launch manifest schema {0}")]
    UnsupportedSchema(u32),
    #[error("launch manifest is missing {0}")]
    Incomplete(&'static str),
    #[error("launch manifest path must be absolute: {}", .0.display())]
    RelativePath(PathBuf),
    #[error("launch manifest must not carry credentials; found field `{0}`")]
    CredentialField(String),
    #[error("{name} hash mismatch: expected {expected}, got {actual}")]
    ArtifactMismatch {
        name: &'static str,
        expected: String,
        actual: String,
    },
    #[error("cannot read {}: {message}", path.display())]
    Read { path: PathBuf, message: String },
    #[error("cannot write {}: {message}", path.display())]
    Write { path: PathBuf, message: String },
    #[error("launch manifest JSON is invalid: {0}")]
    Json(String),
}

impl From<serde_json::Error> for LaunchManifestError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn digest_cache_requires_a_settled_known_timestamp() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        assert!(!digest_metadata_is_settled(None, now));
        assert!(!digest_metadata_is_settled(
            Some(now + Duration::from_secs(1)),
            now
        ));
        assert!(!digest_metadata_is_settled(Some(now), now));
        assert!(!digest_metadata_is_settled(
            Some(now - DIGEST_MTIME_SETTLE_TIME),
            now
        ));
        assert!(digest_metadata_is_settled(
            Some(now - Duration::from_secs(3)),
            now
        ));
    }

    fn identity(root: &Path, name: &str) -> RuntimeBinaryIdentity {
        let executable = root.join(format!("{name}.exe"));
        fs::write(&executable, name.as_bytes()).unwrap();
        RuntimeBinaryIdentity {
            artifact_sha256: sha256_file(&executable).unwrap(),
            executable,
            runtime_digest: format!("sha256:{name}-digest"),
            codex_home: root.join(format!("{name}-home")),
        }
    }

    fn fixture(root: &Path) -> LaunchManifestV1 {
        let map_path = root.join("model-provider-map.json");
        fs::write(&map_path, b"{}").unwrap();
        LaunchManifestV1 {
            schema_version: LAUNCH_MANIFEST_SCHEMA_VERSION,
            launch_id: "launch-1".into(),
            created_at: 10,
            official: identity(root, "official"),
            model_provider_map_sha256: sha256_file(&map_path).unwrap(),
            model_provider_map_path: map_path,
            binding_db: root.join("bindings.sqlite3"),
            official_provider_ids: vec!["openai-official".into()],
            third_party_provider_ids: vec!["qwen".into()],
            attestation_path: root.join("attestation.json"),
            qualification_journal_path: root.join("journal.jsonl"),
            relay: None,
            official_successors: Vec::new(),
            official_helpers: Vec::new(),
        }
    }

    #[test]
    fn a_manifest_written_with_an_enhanced_core_loads_and_ignores_it() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("launch-manifest.json");
        let mut value = serde_json::to_value(fixture(temp.path())).unwrap();
        value["enhanced"] = serde_json::json!({
            "executable": temp.path().join("missing").join("vellum-enhanced-codex.exe"),
            "artifactSha256": "sha256:gone",
            "runtimeDigest": "sha256:enhanced-digest",
            "codexHome": temp.path().join("enhanced-home"),
        });
        value["enhancedCommit"] = "c".repeat(40).into();
        value["featureProfile"] = serde_json::json!({"loopGuard": true});
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

        let manifest = LaunchManifestV1::read(&path).unwrap();
        manifest.verify_on_disk().unwrap();
        assert_eq!(manifest, fixture(temp.path()));
        manifest.providers().require("qwen").unwrap();
    }

    #[test]
    fn official_verification_is_independent_of_the_model_map() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = fixture(temp.path());
        fs::remove_file(&manifest.model_provider_map_path).unwrap();
        manifest.official.verify_on_disk("official").unwrap();
        assert!(manifest.verify_on_disk().is_err());
        fs::write(&manifest.official.executable, b"tampered official").unwrap();
        assert!(matches!(
            manifest.official.verify_on_disk("official"),
            Err(LaunchManifestError::ArtifactMismatch {
                name: "official",
                ..
            })
        ));
    }

    #[test]
    fn round_trips_and_verifies_hashes_on_disk() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = fixture(temp.path());
        let path = temp.path().join("launch-manifest.json");
        manifest.write(&path).unwrap();
        let loaded = LaunchManifestV1::read(&path).unwrap();
        assert_eq!(loaded, manifest);
        loaded.verify_on_disk().unwrap();

        fs::write(&loaded.official.executable, b"tampered").unwrap();
        assert!(
            super::super::app_server_bridge::BridgeConfig::load(&path, vec!["app-server".into()])
                .is_err(),
            "Desktop bridge must reject a tampered Official binary"
        );
        assert!(matches!(
            loaded.verify_on_disk(),
            Err(LaunchManifestError::ArtifactMismatch {
                name: "official",
                ..
            })
        ));
    }

    #[test]
    fn a_credential_shaped_field_never_survives_a_round_trip() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = fixture(temp.path());
        let mut value = serde_json::to_value(&manifest).unwrap();
        value["authorization"] = Value::String("Bearer redacted".into());
        let path = temp.path().join("tainted.json");
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        let loaded = LaunchManifestV1::read(&path).unwrap();
        loaded.assert_credential_free().unwrap();
        assert!(!serde_json::to_string(&loaded).unwrap().contains("Bearer"));
    }

    #[test]
    fn relative_paths_and_missing_providers_fail_closed() {
        let temp = tempfile::tempdir().unwrap();
        let mut manifest = fixture(temp.path());
        manifest.official_provider_ids.clear();
        assert!(matches!(
            manifest.validate(),
            Err(LaunchManifestError::Incomplete("officialProviderIds"))
        ));

        let mut manifest = fixture(temp.path());
        manifest.official.executable = PathBuf::from("codex.exe");
        assert!(matches!(
            manifest.validate(),
            Err(LaunchManifestError::RelativePath(_))
        ));
    }

    #[test]
    fn a_successor_is_only_accepted_by_its_digest() {
        let temp = tempfile::tempdir().unwrap();
        let mut manifest = fixture(temp.path());
        assert!(!manifest.accepts_official_successor("sha256:next"));
        manifest.official_successors.push(OfficialSuccessor {
            artifact_sha256: "sha256:next".into(),
            source: temp.path().join("staged").join("codex.exe"),
            helpers: Vec::new(),
        });
        manifest.validate().unwrap();
        assert!(manifest.accepts_official_successor("sha256:next"));
        assert!(!manifest.accepts_official_successor("sha256:other"));

        manifest.official_successors[0].artifact_sha256 = "next".into();
        assert!(matches!(
            manifest.validate(),
            Err(LaunchManifestError::Incomplete(
                "official successor identity"
            ))
        ));
    }

    #[test]
    fn a_manifest_without_successors_reads_as_before() {
        let temp = tempfile::tempdir().unwrap();
        let manifest = fixture(temp.path());
        let encoded = serde_json::to_value(&manifest).unwrap();
        assert!(encoded.get("officialSuccessors").is_none());
        let decoded: LaunchManifestV1 = serde_json::from_value(encoded).unwrap();
        assert!(decoded.official_successors.is_empty());
    }
}
