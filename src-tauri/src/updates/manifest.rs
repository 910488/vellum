//! Signed update manifest. Signature is over the raw JSON bytes; SHA-256 of
//! each asset is checked only after the signature verifies.

use std::path::Path;

use ed25519_dalek::{Signature, Verifier};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::trust::TrustStore;
use super::UpdateComponent;

pub const MANIFEST_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManifest {
    pub schema_version: u32,
    pub component: UpdateComponent,
    pub version: String,
    pub source_commit: String,
    pub release_tag: String,
    pub sequence: u64,
    pub key_id: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub release_notes: Option<String>,
    pub min_desktop_version: String,
    pub bridge_api_compat: CompatRange,
    pub remote_protocol_compat: CompatRange,
    #[serde(default)]
    pub data_format: DataFormat,
    pub assets: Vec<AssetRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DataFormat {
    #[serde(default = "truth")]
    pub compatible: bool,
    #[serde(default)]
    pub irreversible_migration: bool,
    #[serde(default = "truth")]
    pub rollback_compatible: bool,
}

fn truth() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRef {
    pub platform: String,
    pub arch: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CompatRange(pub String);

impl CompatRange {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn matches(&self, version: &str) -> bool {
        range_matches(&self.0, version)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("update manifest is not valid JSON: {0}")]
    Json(String),
    #[error("update manifest schema {0} is not supported")]
    Schema(u32),
    #[error("update manifest is missing required fields")]
    Incomplete,
    #[error("update signature is missing or not 64 bytes")]
    SignatureLength,
    #[error("no trusted key with id {0}")]
    UnknownKey(String),
    #[error("update signature verification failed")]
    BadSignature,
    #[error("asset {0} SHA-256 mismatch")]
    BadHash(String),
    #[error("asset {0} is missing")]
    MissingAsset(String),
}

/// Verify Ed25519 over `raw` then parse. Hashing the JSON is not trust.
pub fn verify_signed_manifest(
    raw: &[u8],
    signature: &[u8],
    trust: &TrustStore,
) -> Result<UpdateManifest, ManifestError> {
    if signature.len() != 64 {
        return Err(ManifestError::SignatureLength);
    }
    let parsed: UpdateManifest =
        serde_json::from_slice(raw).map_err(|error| ManifestError::Json(error.to_string()))?;
    if parsed.schema_version == 0 || parsed.schema_version > MANIFEST_SCHEMA_VERSION {
        return Err(ManifestError::Schema(parsed.schema_version));
    }
    if parsed.version.trim().is_empty()
        || parsed.release_tag.trim().is_empty()
        || parsed.assets.is_empty()
        || parsed.key_id.trim().is_empty()
    {
        return Err(ManifestError::Incomplete);
    }
    let Some(key) = trust.key_for(&parsed.key_id) else {
        return Err(ManifestError::UnknownKey(parsed.key_id));
    };
    let sig_bytes: [u8; 64] = signature
        .try_into()
        .map_err(|_| ManifestError::SignatureLength)?;
    let signature = Signature::from_bytes(&sig_bytes);
    key.verify(raw, &signature)
        .map_err(|_| ManifestError::BadSignature)?;
    Ok(parsed)
}

/// Asset integrity after a signed manifest has already been accepted.
pub fn verify_asset_sha256(bytes: &[u8], expected: &str) -> Result<(), ManifestError> {
    let expected = expected
        .strip_prefix("sha256:")
        .unwrap_or(expected)
        .to_ascii_lowercase();
    let actual = hex::encode(Sha256::digest(bytes));
    if actual != expected {
        return Err(ManifestError::BadHash(actual));
    }
    Ok(())
}

pub fn verify_asset_file(path: &Path, expected: &str) -> Result<(), ManifestError> {
    let bytes =
        std::fs::read(path).map_err(|_| ManifestError::MissingAsset(path.display().to_string()))?;
    verify_asset_sha256(&bytes, expected)
}

pub fn current_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

pub fn current_arch() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "unknown"
    }
}

/// The machine an asset will run on: this one for Desktop, the SSH
/// host for Remote. Values use the manifest vocabulary (`windows`/`macos`/
/// `linux`, `x64`/`arm64`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetTarget {
    pub platform: String,
    pub arch: String,
}

impl AssetTarget {
    pub fn local() -> Self {
        Self {
            platform: current_platform().into(),
            arch: current_arch().into(),
        }
    }
}

/// One release carries every platform's files, and a bundled release also
/// carries other files (a Desktop manifest has listed the Codex core
/// archives and the `.dmg`). Matching OS/arch alone picked the first of those,
/// so each layer only accepts the one kind of file it can install.
pub fn select_asset<'a>(
    manifest: &'a UpdateManifest,
    component: UpdateComponent,
    target: &AssetTarget,
) -> Option<&'a AssetRef> {
    manifest.assets.iter().find(|asset| {
        asset.platform == target.platform
            && asset.arch == target.arch
            && match component {
                UpdateComponent::Desktop => is_desktop_installer(&asset.name, &asset.platform),
                UpdateComponent::Remote => is_remote_package(&asset.name),
            }
    })
}

/// Remote releases hold one package per host platform; the host is chosen
/// only at download time, so a release qualifies if it has any package.
pub fn has_remote_package(manifest: &UpdateManifest) -> bool {
    manifest
        .assets
        .iter()
        .any(|asset| is_remote_package(&asset.name))
}

fn is_desktop_installer(name: &str, platform: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match platform {
        "windows" => name.ends_with("-setup.exe"),
        "macos" => name.ends_with(".app.tar.gz"),
        _ => false,
    }
}

fn is_remote_package(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("vellum-remote-") && name.ends_with(".tar.gz")
}

pub fn sign_raw(raw: &[u8], signing: &ed25519_dalek::SigningKey) -> [u8; 64] {
    use ed25519_dalek::Signer;
    signing.sign(raw).to_bytes()
}

fn range_matches(spec: &str, version: &str) -> bool {
    let Some(ver) = parse_version(version) else {
        return false;
    };
    let spec = spec.trim();
    if spec == "*" || spec.is_empty() {
        return true;
    }
    spec.split(|ch: char| ch == ',' || ch.is_whitespace())
        .filter(|part| !part.is_empty())
        .all(|part| {
            let part = part.trim();
            if let Some(rest) = part.strip_prefix(">=") {
                parse_version(rest)
                    .map(|bound| ver >= bound)
                    .unwrap_or(false)
            } else if let Some(rest) = part.strip_prefix("<=") {
                parse_version(rest)
                    .map(|bound| ver <= bound)
                    .unwrap_or(false)
            } else if let Some(rest) = part.strip_prefix('<') {
                parse_version(rest)
                    .map(|bound| ver < bound)
                    .unwrap_or(false)
            } else if let Some(rest) = part.strip_prefix('>') {
                parse_version(rest)
                    .map(|bound| ver > bound)
                    .unwrap_or(false)
            } else if let Some(rest) = part.strip_prefix('=') {
                parse_version(rest)
                    .map(|bound| ver == bound)
                    .unwrap_or(false)
            } else {
                parse_version(part)
                    .map(|bound| ver == bound)
                    .unwrap_or(false)
            }
        })
}

pub(crate) fn normalize_semver(value: &str) -> String {
    let value = value.trim().trim_start_matches('v');
    let parts: Vec<&str> = value.split('.').collect();
    match parts.len() {
        1 => format!("{}.0.0", parts[0]),
        2 => format!("{}.{}.0", parts[0], parts[1]),
        _ => value.to_string(),
    }
}

pub fn parse_version(value: &str) -> Option<semver::Version> {
    semver::Version::parse(&normalize_semver(value)).ok()
}

#[cfg(test)]
mod asset_selection_tests {
    use super::*;

    fn asset(platform: &str, arch: &str, name: &str) -> AssetRef {
        AssetRef {
            platform: platform.into(),
            arch: arch.into(),
            name: name.into(),
            size: 1,
            sha256: "aa".into(),
        }
    }

    fn target(platform: &str, arch: &str) -> AssetTarget {
        AssetTarget {
            platform: platform.into(),
            arch: arch.into(),
        }
    }

    /// Asset order of the published `desktop-v0.2.10-nightly.20260914.2.1`
    /// manifest: core archives sort before the installers.
    fn bundled_desktop_manifest() -> UpdateManifest {
        UpdateManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            component: UpdateComponent::Desktop,
            version: "0.2.10".into(),
            source_commit: "c".into(),
            release_tag: "desktop-v0.2.10".into(),
            sequence: 1,
            key_id: "k".into(),
            prerelease: true,
            release_notes: None,
            min_desktop_version: "0.2.0".into(),
            bridge_api_compat: CompatRange::new("*"),
            remote_protocol_compat: CompatRange::new("*"),
            data_format: DataFormat::default(),
            assets: vec![
                asset(
                    "macos",
                    "arm64",
                    "enhanced-codex-core-aarch64-apple-darwin.tar.gz",
                ),
                asset(
                    "windows",
                    "x64",
                    "enhanced-codex-core-x86_64-pc-windows-msvc.zip",
                ),
                asset("macos", "arm64", "Vellum_0.2.10_aarch64-macos-arm64.dmg"),
                asset("windows", "x64", "Vellum_0.2.10_x64-setup.exe"),
                asset("macos", "arm64", "Vellum-macos-arm64.app.tar.gz"),
            ],
        }
    }

    #[test]
    fn desktop_picks_the_installer_not_a_bundled_core_or_dmg() {
        let manifest = bundled_desktop_manifest();
        let pick = |platform, arch| {
            select_asset(&manifest, UpdateComponent::Desktop, &target(platform, arch))
                .map(|asset| asset.name.as_str())
        };
        assert_eq!(pick("windows", "x64"), Some("Vellum_0.2.10_x64-setup.exe"));
        assert_eq!(
            pick("macos", "arm64"),
            Some("Vellum-macos-arm64.app.tar.gz")
        );
        assert_eq!(pick("macos", "x64"), None);
        assert_eq!(pick("linux", "x64"), None);
    }

    #[test]
    fn remote_picks_the_package_for_the_host_not_this_machine() {
        let mut manifest = bundled_desktop_manifest();
        manifest.component = UpdateComponent::Remote;
        manifest.assets = vec![
            asset("linux", "arm64", "vellum-remote-linux-arm64.tar.gz"),
            asset("linux", "x64", "vellum-remote-linux-x64.tar.gz"),
            asset("macos", "arm64", "vellum-remote-darwin-arm64.tar.gz"),
        ];
        let pick = |platform, arch| {
            select_asset(&manifest, UpdateComponent::Remote, &target(platform, arch))
                .map(|asset| asset.name.as_str())
        };
        assert_eq!(pick("linux", "x64"), Some("vellum-remote-linux-x64.tar.gz"));
        assert_eq!(
            pick("linux", "arm64"),
            Some("vellum-remote-linux-arm64.tar.gz")
        );
        assert_eq!(
            pick("macos", "arm64"),
            Some("vellum-remote-darwin-arm64.tar.gz")
        );
        assert_eq!(pick("windows", "x64"), None);
        assert!(has_remote_package(&manifest));
        assert!(!has_remote_package(&bundled_desktop_manifest()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::trust::TrustStore;
    use ed25519_dalek::SigningKey;

    fn sample_manifest(key_id: &str) -> (Vec<u8>, UpdateManifest) {
        let manifest = UpdateManifest {
            schema_version: MANIFEST_SCHEMA_VERSION,
            component: UpdateComponent::Desktop,
            version: "0.3.0".into(),
            source_commit: "abc".into(),
            release_tag: "desktop-v0.3.0".into(),
            sequence: 3,
            key_id: key_id.into(),
            prerelease: false,
            release_notes: Some("notes".into()),
            min_desktop_version: "0.2.0".into(),
            bridge_api_compat: CompatRange::new(">=1.0.0 <2.0.0"),
            remote_protocol_compat: CompatRange::new(">=3 <5"),
            data_format: DataFormat::default(),
            assets: vec![AssetRef {
                platform: "windows".into(),
                arch: "x64".into(),
                name: "Vellum_0.3.0_x64-setup.exe".into(),
                size: 4,
                sha256: hex::encode(Sha256::digest(b"nsis")),
            }],
        };
        let raw = serde_json::to_vec(&manifest).unwrap();
        (raw, manifest)
    }

    #[test]
    fn signed_manifest_round_trip() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let trust = TrustStore::from_key("k1", signing.verifying_key());
        let (raw, expected) = sample_manifest("k1");
        let sig = sign_raw(&raw, &signing);
        let parsed = verify_signed_manifest(&raw, &sig, &trust).unwrap();
        assert_eq!(parsed.version, expected.version);
    }

    #[test]
    fn bad_signature_is_rejected_even_when_json_parses() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let trust = TrustStore::from_key("k1", signing.verifying_key());
        let (raw, _) = sample_manifest("k1");
        let sig = sign_raw(&raw, &other);
        match verify_signed_manifest(&raw, &sig, &trust) {
            Err(ManifestError::BadSignature) => {}
            other => panic!("expected BadSignature, got {other:?}"),
        }
    }

    #[test]
    fn hash_is_not_source_trust() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let trust = TrustStore::from_key("k1", signing.verifying_key());
        let (raw, _) = sample_manifest("k1");
        // Correct SHA-256 of the JSON must not admit an unsigned manifest.
        let _json_hash = hex::encode(Sha256::digest(&raw));
        assert!(matches!(
            verify_signed_manifest(&raw, &[], &trust),
            Err(ManifestError::SignatureLength)
        ));
        assert!(matches!(
            verify_signed_manifest(&raw, &[0u8; 64], &trust),
            Err(ManifestError::BadSignature)
        ));
    }

    #[test]
    fn asset_hash_mismatch_is_reported() {
        assert!(verify_asset_sha256(b"abc", "00").is_err());
        verify_asset_sha256(b"abc", &hex::encode(Sha256::digest(b"abc"))).unwrap();
    }

    #[test]
    fn compat_range_accepts_compound_bounds() {
        let range = CompatRange::new(">=1.0.0 <2.0.0");
        assert!(range.matches("1.4.2"));
        assert!(!range.matches("2.0.0"));
        assert!(!range.matches("0.9.9"));
    }

    #[test]
    fn schema_one_remains_valid_for_existing_desktop_releases() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let trust = TrustStore::from_key("k1", signing.verifying_key());
        let (_, mut manifest) = sample_manifest("k1");
        manifest.schema_version = 1;
        let raw = serde_json::to_vec(&manifest).unwrap();
        let signature = sign_raw(&raw, &signing);
        verify_signed_manifest(&raw, &signature, &trust).unwrap();
    }
}
