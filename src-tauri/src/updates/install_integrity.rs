//! Startup verification and best-effort cleanup of retired installer images.
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const SIDECARS: [&str; 2] = ["vellum-codex-app-server.exe", "vellum-codex-relay.exe"];
/// The core earlier versions installed, with the helpers it needed beside it
/// (about 400 MB together). No installer replaces them any more, so nothing
/// else would remove them after an upgrade.
const RETIRED_CORE: [&str; 4] = [
    "vellum-enhanced-codex.exe",
    "codex-code-mode-host.exe",
    "codex-command-runner.exe",
    "codex-windows-sandbox-setup.exe",
];

pub fn verify_bridge(path: Option<&Path>, expected: Option<&str>) -> Result<(), String> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let path = path.ok_or_else(|| format!("bundled bridge missing; expected {expected}"))?;
    let bytes =
        std::fs::read(path).map_err(|error| format!("bridge {}: {error}", path.display()))?;
    let actual = format!("sha256:{:x}", Sha256::digest(bytes));
    if actual != expected {
        return Err(format!(
            "bridge {}: expected {expected}, got {actual}",
            path.display()
        ));
    }
    Ok(())
}

pub fn cleanup_retired_images(directory: &Path) {
    // No recursion or wildcard deletion outside known install directories.
    for dir in [directory.to_path_buf(), directory.join("binaries")] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let retired_core = RETIRED_CORE
                .iter()
                .any(|base| name == *base || name.starts_with(&format!("{base}.old-")));
            let replaced_sidecar = SIDECARS.iter().any(|base| {
                name.starts_with(&format!("{base}.old-"))
                    && entry.path().with_file_name(base).is_file()
            });
            if (retired_core || replaced_sidecar)
                && entry.file_type().is_ok_and(|kind| kind.is_file())
            {
                let _ = std::fs::remove_file(entry.path()); // Running images remain until a later startup.
            }
        }
    }
}

pub fn installed_bridge_integrity() -> Result<(), String> {
    let path: Option<PathBuf> =
        crate::enhanced_runtime::desktop_manager::packaged_bridge_executable();
    verify_bridge(
        path.as_deref(),
        crate::enhanced_runtime::desktop_manager::bundled_bridge_sha256(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_bridge_and_missing_bridge_fail_even_if_desktop_version_matches() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bridge.exe");
        std::fs::write(&path, b"old").unwrap();
        let expected = format!("sha256:{:x}", Sha256::digest(b"new"));
        assert!(verify_bridge(Some(&path), Some(&expected))
            .unwrap_err()
            .contains("expected"));
        assert!(verify_bridge(None, Some(&expected)).is_err());
        std::fs::write(&path, b"new").unwrap();
        assert!(verify_bridge(Some(&path), Some(&expected)).is_ok());
    }
    #[test]
    fn cleanup_only_removes_known_retired_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("vellum-codex-app-server.exe.old-1-2");
        let keep = dir.path().join("unrelated.exe.old-1-2");
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(&keep, b"keep").unwrap();
        // An unreplaced image may be the user's only remaining bridge.
        cleanup_retired_images(dir.path());
        assert!(old.exists());
        std::fs::write(dir.path().join("vellum-codex-app-server.exe"), b"new").unwrap();
        cleanup_retired_images(dir.path());
        assert!(!old.exists());
        assert!(keep.exists());
    }

    #[test]
    fn cleanup_removes_the_core_an_earlier_version_installed() {
        let dir = tempfile::tempdir().unwrap();
        let binaries = dir.path().join("binaries");
        std::fs::create_dir_all(&binaries).unwrap();
        let core = binaries.join("vellum-enhanced-codex.exe");
        let retired = binaries.join("vellum-enhanced-codex.exe.old-1-2");
        let relay = binaries.join("vellum-codex-relay.exe");
        let helpers = [
            "codex-code-mode-host.exe",
            "codex-command-runner.exe",
            "codex-windows-sandbox-setup.exe",
        ]
        .map(|name| binaries.join(name));
        for path in [&core, &retired, &relay].into_iter().chain(&helpers) {
            std::fs::write(path, b"image").unwrap();
        }
        cleanup_retired_images(dir.path());
        assert!(!core.exists() && !retired.exists());
        assert!(helpers.iter().all(|helper| !helper.exists()));
        assert!(relay.exists());
    }
}
