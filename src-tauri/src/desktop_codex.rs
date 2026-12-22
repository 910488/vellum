//! The Codex core that Codex Desktop runs: where it is, what version it
//! reports and which app-server schema it speaks.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::process::background_command;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DesktopCodexIdentity {
    pub version: String,
    pub schema_sha256: String,
    pub binary: String,
}

/// Binary identity used to key the desktop identity/schema cache below:
/// path, size, and mtime. Cheap to `stat()` on every call, and changes
/// exactly when the bundled Codex core is actually replaced (an app
/// update), so a cache hit here is always correct — never a staleness
/// tradeoff — unlike a TTL-based cache would be.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DesktopBinaryIdentity {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
}

static DESKTOP_IDENTITY_CACHE: std::sync::OnceLock<
    std::sync::Mutex<Option<(DesktopBinaryIdentity, DesktopCodexIdentity)>>,
> = std::sync::OnceLock::new();

/// Probes the bundled Codex core's version and schema hash. Both require
/// spawning a subprocess (`--version`, and `app-server generate-json-schema`
/// which writes real schema files to a temp dir and hashes them back) — real
/// work callers like `compatibility_status` used to repeat on every refresh.
/// Cached by [`DesktopBinaryIdentity`]: unless the bundled binary itself
/// changed (an app update), the previous probe result is still correct.
pub fn desktop_identity() -> AppResult<DesktopCodexIdentity> {
    let binary = desktop_binary().ok_or_else(|| {
        AppError::Message("DesktopCodexUnavailable: bundled Codex core was not found".into())
    })?;
    let metadata = fs::metadata(&binary)
        .map_err(|error| AppError::Message(format!("stat bundled Codex core: {error}")))?;
    let modified = metadata
        .modified()
        .map_err(|error| AppError::Message(format!("stat bundled Codex core: {error}")))?;
    let key = DesktopBinaryIdentity {
        path: binary.clone(),
        len: metadata.len(),
        modified,
    };

    let cache = DESKTOP_IDENTITY_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Some((cached_key, cached_identity)) = cache.lock().expect("state poisoned").as_ref() {
        if cached_key == &key {
            return Ok(cached_identity.clone());
        }
    }

    let version = core_version(&binary)?;
    let schema_sha256 = desktop_schema_hash(&binary)?;
    let identity = DesktopCodexIdentity {
        version,
        schema_sha256,
        binary: binary.to_string_lossy().to_string(),
    };
    *cache.lock().expect("state poisoned") = Some((key, identity.clone()));
    Ok(identity)
}

/// The version a Codex core reports for itself, as `desktop_identity` reads it.
pub fn core_version(binary: &Path) -> AppResult<String> {
    let output = background_command(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            AppError::Message(format!("Desktop Codex version probe failed: {error}"))
        })?;
    if !output.status.success() {
        return Err(AppError::Message(
            "Desktop Codex version probe returned a failure".into(),
        ));
    }
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(version_token(&text)
        .filter(|version| valid_version(version))
        .ok_or_else(|| AppError::Message("Desktop Codex reported an invalid version".into()))?
        .to_string())
}

/// The Official core Codex Desktop runs.
///
/// Desktop used to unpack its core into `bin\<hash>\` and run it from there,
/// so the newest copy was the current core. 26.1209 runs the core it ships in
/// its package and no longer makes the copy, so the newest copy left behind
/// is whatever an older Desktop unpacked: on 2026-12-12 a 0.174 core under a
/// Desktop shipping 0.177.1. Vellum pinned that, checked Enhanced
/// compatibility against it, and every launch then reported Official drift.
///
/// So the core shipped beside the running Desktop (or, with none running, the
/// newest installed package) decides. A copy with the same bytes is still
/// preferred, since it is what Desktop runs where it makes copies; the shipped
/// file itself is used only where this process may execute it, and otherwise
/// the newest copy stays the answer, as before.
#[cfg(target_os = "windows")]
fn desktop_binary() -> Option<PathBuf> {
    let root = dirs::data_local_dir()?
        .join("OpenAI")
        .join("Codex")
        .join("bin");
    let shipped = crate::commands::runtime::codex_desktop_executable()
        .and_then(|desktop| crate::enhanced_runtime::official_drift::desktop_shipped_core(&desktop))
        .or_else(|| {
            crate::enhanced_runtime::official_drift::staged_desktop_cores()
                .into_iter()
                .next()
        });
    choose_desktop_binary(
        codex_binaries_newest_first(&root, "codex.exe"),
        shipped.as_deref(),
        same_bytes,
        crate::enhanced_runtime::official_drift::may_execute,
    )
}

/// See [`desktop_binary`].
#[cfg(any(target_os = "windows", test))]
fn choose_desktop_binary(
    copies: Vec<PathBuf>,
    shipped: Option<&Path>,
    same: impl Fn(&Path, &Path) -> bool,
    runnable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let Some(shipped) = shipped else {
        return copies.into_iter().next();
    };
    if let Some(copy) = copies.iter().find(|copy| same(copy, shipped)) {
        return Some(copy.clone());
    }
    if runnable(shipped) {
        return Some(shipped.to_path_buf());
    }
    copies.into_iter().next()
}

/// Same length, then same digest. Cores are a few hundred MB, so a digest is
/// computed only for files of equal length and remembered per file state.
#[cfg(target_os = "windows")]
fn same_bytes(left: &Path, right: &Path) -> bool {
    let (Ok(left_meta), Ok(right_meta)) = (fs::metadata(left), fs::metadata(right)) else {
        return false;
    };
    left_meta.len() == right_meta.len()
        && cached_digest(left, &left_meta).is_some_and(|digest| {
            cached_digest(right, &right_meta).as_deref() == Some(digest.as_str())
        })
}

#[cfg(target_os = "windows")]
fn cached_digest(path: &Path, metadata: &fs::Metadata) -> Option<String> {
    type Key = (PathBuf, u64, Option<std::time::SystemTime>);
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<Key, String>>> =
        std::sync::OnceLock::new();
    let key = (path.to_path_buf(), metadata.len(), metadata.modified().ok());
    let cache = CACHE.get_or_init(Default::default);
    if let Some(digest) = cache.lock().ok()?.get(&key) {
        return Some(digest.clone());
    }
    let digest = crate::enhanced_runtime::launch_manifest::sha256_file(path).ok()?;
    cache.lock().ok()?.insert(key, digest.clone());
    Some(digest)
}

#[cfg(target_os = "macos")]
fn desktop_binary() -> Option<PathBuf> {
    crate::install_paths::macos_codex_desktop_cli_candidates(dirs::home_dir().as_deref())
        .into_iter()
        .find(|path| path.is_file())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn desktop_binary() -> Option<PathBuf> {
    None
}

#[cfg(target_os = "windows")]
fn codex_binaries_newest_first(root: &Path, name: &str) -> Vec<PathBuf> {
    let mut candidates = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path().join(name);
            let modified = path.metadata().ok()?.modified().ok()?;
            path.is_file().then_some((modified, path))
        })
        .collect::<Vec<_>>();
    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.0));
    candidates.into_iter().map(|(_, path)| path).collect()
}

fn desktop_schema_hash(binary: &Path) -> AppResult<String> {
    let output = tempfile::tempdir()
        .map_err(|error| AppError::Message(format!("create schema probe directory: {error}")))?;
    let status = background_command(binary)
        .args(["app-server", "generate-json-schema", "--out"])
        .arg(output.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .status()
        .map_err(|error| AppError::Message(format!("Desktop schema probe failed: {error}")))?;
    if !status.success() {
        return Err(AppError::Message(format!(
            "DesktopCodexSchemaUnavailable: app-server schema generation returned {status}"
        )));
    }
    let mut files = Vec::new();
    collect_files(output.path(), output.path(), &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));
    if files.is_empty() {
        return Err(AppError::Message(
            "DesktopCodexSchemaUnavailable: schema output was empty".into(),
        ));
    }
    let mut hasher = Sha256::new();
    for (relative, path) in files {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        hasher.update(fs::read(path).map_err(|error| AppError::Message(error.to_string()))?);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn collect_files(root: &Path, current: &Path, files: &mut Vec<(String, PathBuf)>) -> AppResult<()> {
    for entry in fs::read_dir(current).map_err(|error| AppError::Message(error.to_string()))? {
        let entry = entry.map_err(|error| AppError::Message(error.to_string()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, files)?;
        } else if path.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|error| AppError::Message(error.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            files.push((relative, path));
        }
    }
    Ok(())
}

pub(crate) fn version_token(value: &str) -> Option<&str> {
    value.split_whitespace().find(|part| {
        part.chars()
            .next()
            .is_some_and(|character| character.is_ascii_digit())
    })
}

pub(crate) fn valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_core_shipped_with_desktop_wins_over_a_stale_unpacked_copy() {
        let stale = PathBuf::from(r"C:\bin\old\codex.exe");
        let current = PathBuf::from(r"C:\bin\new\codex.exe");
        let shipped = PathBuf::from(r"C:\WindowsApps\pkg\app\resources\codex.exe");
        let same_as_shipped = |left: &Path, right: &Path| {
            (left == current && right == shipped) || (left == shipped && right == current)
        };

        // Desktop 26.1209 makes no copy: only an old one is left.
        assert_eq!(
            choose_desktop_binary(vec![stale.clone()], Some(&shipped), |_, _| false, |_| true),
            Some(shipped.clone())
        );
        // A copy of the shipped bytes is what Desktop runs where it copies.
        assert_eq!(
            choose_desktop_binary(
                vec![stale.clone(), current.clone()],
                Some(&shipped),
                same_as_shipped,
                |_| true
            ),
            Some(current.clone())
        );
        // Where the package's file may not be executed, keep the old answer.
        assert_eq!(
            choose_desktop_binary(vec![stale.clone()], Some(&shipped), |_, _| false, |_| false),
            Some(stale.clone())
        );
        // No Desktop package found at all: the newest copy, as before.
        assert_eq!(
            choose_desktop_binary(vec![stale.clone()], None, |_, _| false, |_| true),
            Some(stale)
        );
    }

    #[test]
    fn version_tokens_preserve_prerelease_identity() {
        assert_eq!(
            version_token("codex-cli 0.147.0-alpha.6.5"),
            Some("0.147.0-alpha.6.5")
        );
        assert!(valid_version("0.147.0-alpha.6.5"));
        assert!(!valid_version("../../0.147.0"));
    }
}
