use sha2::{Digest, Sha256};

fn main() {
    println!(
        "cargo:rustc-env=VELLUM_BUILD_TARGET={}",
        std::env::var("TARGET").unwrap_or_default()
    );
    record_bridge_sidecar();
    let relay_pointer = std::path::PathBuf::from("binaries/vellum-codex-relay.dev-path");
    println!("cargo:rerun-if-changed={}", relay_pointer.display());
    let relay = if std::env::var("PROFILE").as_deref() == Ok("debug") {
        std::fs::read_to_string(&relay_pointer)
            .ok()
            .map(|value| value.trim().replace('\\', "/"))
            .filter(|value| value.starts_with("binaries/dev/") && !value.contains(".."))
            .unwrap_or_default()
    } else {
        format!(
            "binaries/vellum-codex-relay{}",
            if std::env::var("TARGET")
                .unwrap_or_default()
                .contains("windows")
            {
                ".exe"
            } else {
                ""
            }
        )
    };
    println!("cargo:rerun-if-changed={relay}");
    let relay_digest = std::fs::read(&relay)
        .ok()
        .map(|bytes| format!("sha256:{:x}", Sha256::digest(bytes)))
        .unwrap_or_default();
    println!("cargo:rustc-env=VELLUM_BUNDLED_RELAY_SHA256={relay_digest}");
    println!("cargo:rustc-env=VELLUM_BUNDLED_RELAY_RELATIVE_PATH={relay}");
    tauri_build::build()
}

/// Records the identity of the packaged App Server bridge.
///
/// `CODEX_CLI_PATH` points Codex Desktop at this file, so a release has to be
/// able to say which bytes it shipped. The sidecar is staged by
/// `scripts/build-sidecar.mjs` before the app compiles; when it is absent (a
/// plain `cargo build`, or a check-only run) the value is empty rather than
/// wrong, and `packaged_bridge_executable()` reports the gap at runtime.
fn record_bridge_sidecar() {
    let suffix = if std::env::var("TARGET")
        .unwrap_or_default()
        .contains("windows")
    {
        ".exe"
    } else {
        ""
    };
    let pointer = std::path::PathBuf::from("binaries/vellum-codex-app-server.dev-path");
    println!("cargo:rerun-if-changed={}", pointer.display());
    let relative = if std::env::var("PROFILE").as_deref() == Ok("debug") {
        std::fs::read_to_string(&pointer)
            .ok()
            .map(|value| value.trim().replace('\\', "/"))
            .filter(|value| value.starts_with("binaries/dev/") && !value.contains(".."))
            .unwrap_or_default()
    } else {
        format!("binaries/vellum-codex-app-server{suffix}")
    };
    let staged = std::path::PathBuf::from(&relative);
    println!("cargo:rerun-if-changed={}", staged.display());
    let digest = std::fs::read(&staged)
        .map(|bytes| format!("sha256:{:x}", Sha256::digest(bytes)))
        .unwrap_or_default();
    println!("cargo:rustc-env=VELLUM_BUNDLED_BRIDGE_SHA256={digest}");
    println!("cargo:rustc-env=VELLUM_BUNDLED_BRIDGE_RELATIVE_PATH={relative}");
}
