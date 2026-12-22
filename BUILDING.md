# Building Vellum

`main` is the single desktop source branch for both Windows and macOS. Every
push that changes desktop code runs the `Desktop Builds` GitHub Actions
workflow and publishes both installers as workflow artifacts.

Proxy and provider changes must follow `docs/protocol-source-of-truth.md`.

## The App Server bridge and the relay

`pnpm run build:sidecar` builds the `vellum-codex-app-server` package (not the
Desktop Tauri package) and stages it into `src-tauri/binaries/`, where the
bundler picks it up as a resource. Identical bytes are not copied again, so
`build.rs` does not see a fresh timestamp. It runs automatically as part of
`beforeBuildCommand`, so a normal `pnpm run build` covers it; run it by hand
only when producing an installer some other way.

`pnpm run dev` similarly runs `build:sidecar:dev` before Tauri compiles the
development host. Debug sidecars are hash-addressed under
`src-tauri/binaries/dev/`, so a bridge still serving Codex Desktop cannot lock
the next development build. Do not replace that with a bare
`cargo build -p vellum-codex-app-server --bin vellum-codex-app-server`: that updates `target/debug` but
does not stage the bytes whose digest `build.rs` embeds in the Vellum host,
leaving Settings with a correct fail-closed bridge hash mismatch.

The multi-client Remote Control relay is also a **Desktop component**. Its
source lives in the public, commit-pinned
[`910488/enhanced-codex-core`](https://github.com/910488/enhanced-codex-core)
repository so it can reuse Codex's authenticated Remote Control transport,
while `build-sidecar` stages it beside the App Server bridge in
`src-tauri/binaries/` and the Desktop manifest pins its bytes. It is
not part of the Linux Remote payload. When a Desktop build has no verified
`vellum-codex-relay` binary, the bridge deliberately falls back to a single
Remote Control owner on Official Codex.

The sidecar matters because Codex Desktop launches `CODEX_CLI_PATH` directly:
the bridge has to be a real standalone executable that ships with Vellum, not a
mode flag on the Vellum binary. `build.rs` records its SHA-256 into the build
manifest, and the app refuses to arm any bridge binary whose hash does not
match what the release shipped. The bridge starts the Official Codex that the
installed Desktop ships; Vellum does not bundle a Codex of its own.

A plain `cargo build` stages no sidecar; the recorded hash is then empty and
Settings reports the bridge as missing rather than pretending it is there.

## Replacing a bridge that is running

Windows Desktop hot updates use `tauri.hot-update.conf.json`; the full
installer and the hot update share the same NSIS hooks, which retire the
running bridge and relay images before the payload is written. POSTINSTALL
restores any retired executable that the payload did not replace; startup
cleanup deletes an old image only when its original path already contains a
replacement.

Run `scripts/qa/test-installer-locked-bridge.ps1` for an isolated Windows
regression using disposable fake executables. It exercises locked replacement,
retirement rollback, and POSTINSTALL recovery; it never invokes the production
global taskkill hook.

### Full installers and component-only hot updates

`Desktop Builds` produces the full offline installers. Before NSIS and DMG are
built, it stages the Linux Remote Agent, Broker, pinned Codex, and
`proxy-image.tar` for both architectures. The normal `build-sidecar` path
stages the App Server bridge and the relay. `tauri.conf.json` then bundles
both components into each installer.

`Publish signed hot update` is different: its selector publishes exactly one
of `desktop-v*` or `remote-v*`. For the `desktop` choice,
`src-tauri/tauri.hot-update.conf.json` keeps the Remote Manager payload and the
Desktop bridge and relay resources:

```
pnpm tauri build --bundles nsis --config src-tauri/tauri.hot-update.conf.json
```

Arrays are replaced rather than merged, so the hot update carries exactly the
resources that file names.

The Remote Manager payload has to ride along with every Desktop build:
`build.rs` compiles the SHA-256 of `resources/remote/manifest.json` into the
executable, so a Desktop update without its own payload reports
`ReleaseManifestUnavailable` for every one-click deploy, and a payload left on
disk by an earlier version fails that hash. The release workflow's
`desktop-remote-payload` jobs therefore stage the Linux payload
(`build-local-release.sh stage-only`) and then the Darwin ARM64 one
(`stage-remote-darwin-payload.sh`) before either Desktop updater builds.

When checking a build locally, note that `release_resource_roots()` also looks
at the compile-time `CARGO_MANIFEST_DIR`, so on the machine that built it the
app finds the manifest in the source tree and behaves as if the payload
shipped. Only a clean machine shows the real behaviour.

### Releases

`pnpm run build:sidecar` builds the bridge and stages the relay. It downloads
the commit-addressed archive for the current Rust host target from
`910488/enhanced-codex-core`, verifies its SHA-256 against
`enhanced-runtime.lock.json`, caches it under `target/enhanced-runtime/`, and
takes only `vellum-codex-relay` out of it. A release build fails when the
archive does not match or carries no relay. A local directory holding a built
relay is available as an explicit offline/development override:

```
VELLUM_RELAY_DIR=C:/path/to/codex-rs/target/release pnpm run build:sidecar
```

To move to a newer relay, update the pin and commit the lock file:

```
node scripts/sync-enhanced-runtime-lock.mjs --release latest
```

`--release` also accepts one explicit `vellum-core-<40-hex>` tag.

### Manual bundled releases

`Manual bundled releases` is the end-to-end GitHub Actions entry
point for a signed Desktop release. Generated preview versions use
`<next-patch>-nightly.<UTC-date>.<run-number>.<run-attempt>`, so Stable clients
ignore them, Preview clients can select them, and a rerun remains immutable.

A Stable run requires an explicit non-prerelease SemVer; a Preview run accepts
one or generates the version. `source_ref` selects the Vellum source, and with
it the pinned relay. Turning off `publish` leaves the signed release as a draft.

The entry workflow resolves `source_ref` to one full `source_sha` before the
Desktop release starts; every build and signing checkout is pinned to that commit. The signing job verifies HEAD
against the resolved SHA, release notes end at it, and the manifest records the
actual checkout HEAD rather than the workflow event's `GITHUB_SHA`. New release
tags also target that SHA.

To verify on the next authorized release run, dispatch with a branch source,
record resolve's SHA, then push a harmless commit to that branch while builds
are running. All platform and signing checkouts, manifest `sourceCommit`, and
release tag must still name the original SHA; generated notes must omit the
later commit.

For testing or publishing one hot-update surface independently, run the
`Publish signed hot update` Action. Its `component` selector maps directly to
the updater streams: `desktop` builds the Vellum app and `remote` builds the
Remote package. Choose
`pre-release` for a Desktop Preview-channel test or `release` for the Stable
channel. A release requires an explicit non-prerelease SemVer; a prerelease
may omit the version, in which case the workflow generates a unique next-patch
`preview` version. Keep `publish` enabled for an installed Desktop to discover
the result—draft releases are intentionally invisible to update checks.

This separation applies only to hot updates. `Desktop Builds` intentionally
continues to produce self-contained NSIS and DMG installers with every
component for clean/offline installation.

Windows self-updates launch NSIS with `/P /UPDATE /R` (passive progress, then
relaunch). The preinstall hook retires bridge and relay images with unique
`.old-*` names before writing their replacements; a failed rename restores
this run's retired images in reverse order, then aborts the installation
after relaunching the existing Desktop so the user is not left
without Vellum. Startup checks the packaged bridge against this host's embedded
digest before marking the Desktop update applied. An incomplete install stays
failed across background checks unless a strictly newer release supersedes the
failed version, and can retry its verified cached installer
from the update panel. Startup removes retired images that are no longer locked.

Run `powershell -NoProfile -ExecutionPolicy Bypass -File
scripts/qa/test-installer-locked-bridge.ps1` on Windows with Tauri's cached NSIS
toolset. It creates isolated fake executables under the temp directory, models
immediate respawn, demonstrates the failed legacy overwrite, and runs an actual
NSIS test installer using the production rename macro. It never runs the global
sidecar taskkill hook or changes the installed Vellum. Artifacts are retained
under the printed temp path for inspection.

The renderer preview is `/preview/updates-preview.html` on an isolated Vite port.

## Build macOS locally

On a Mac with Node.js, pnpm, Rust, Docker Desktop, and the Xcode command-line
tools installed:

```bash
pnpm install --frozen-lockfile
pnpm run build:mac
```

This builds and embeds the complete Remote Manager deployment payload for
Linux amd64 and arm64 plus the Darwin ARM64 Agent and native proxy daemon,
downloads and verifies the pinned relay matching the
Mac's Rust host target (`aarch64-apple-darwin` or
`x86_64-apple-darwin`), and then creates the DMG. A small DMG without these
generated resources or the relay is not a release build. Intel Mac is
not a Remote Manager deploy target.

The DMG is written to:

```text
target/release/bundle/dmg/*.dmg
```

## Build Windows locally

## Build the `main` branch from a multi-worktree checkout

Run this from any Vellum worktree that contains the script:

```powershell
pnpm run build:main
```

`build:main` fetches `origin` and resolves an explicit source ref (default
`origin/main`). A default main-release is produced only when that worktree is
clean, the requested source ref is exactly `origin/main`, and `HEAD` equals
`git rev-parse origin/main`. A dirty or stale `main` checkout, or any custom
`-SourceRef`, fails immediately instead of embedding local edits. Custom refs
can only produce a development artifact when `-AllowDevelopment` is passed.

Before the Tauri NSIS step, `build:main` always runs
`scripts/build-local-release.ps1 -Mode stage-only`. That rebuilds Linux
amd64 and arm64 Agent, Broker, Codex, and the proxy image from the current
source fingerprint. `-Resume` is refused. Missing `manifest.json`, a missing
architecture artifact, a `releaseVersion` other than `package.json`, or a
proxy image that does not match this source fail the installer build. A
checkout that only contains `resources/remote/README.md` cannot ship.

A named clean repair worktree may be passed with `-SourceWorktree` and
`-AllowDevelopment` for validation. That artifact is recorded as
`development` under an isolated directory and must not be labeled a main
release.

The Tauri step also downloads and verifies the pinned
`x86_64-pc-windows-msvc` relay archive.

### Do not use this loop to develop Remote Manager

Everything above exists to produce a release, and it rebuilds both
architectures, both proxy images, and re-downloads the pinned Codex every
time because a release must be buildable from nothing. Iterating on the
Agent, the Broker, or the Desktop's remote code through it wastes most of
that work on artifacts that did not change.

`docs/remote-dev-loop.md` describes the development loop: a disposable
container that offers the three host preconditions Remote Manager checks, a
staging script that rebuilds only what changed, and an end-to-end test that
drives the real Desktop code over real SSH.

```powershell
pnpm run dev:host:up      # boot the disposable Linux target
pnpm run remote:e2e       # Agent/Broker only -- no manifest, no installer
pnpm run remote:e2e:full  # plus manifest verification and pinned Codex
```

A payload staged that way carries a `+dev.<fingerprint>` releaseVersion, so
`Assert-VellumStagedRemotePayload` rejects it and it can never reach an
installer. Re-run `build-local-release.ps1` before building a release.

```powershell
pnpm run build:main
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-main.ps1 -ValidateOnly
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build-main.ps1 -SourceWorktree <repair> -AllowDevelopment
```

`-ValidateOnly` checks the source gate only. It never writes or rewrites a
release manifest, so a leftover binary cannot be relabeled as the current
commit. If a commit-addressed artifact manifest already exists, ValidateOnly
compares its commit, version, and release kind against the resolved source.

Tauri and Rust output is commit-addressed and isolated by release kind:

```text
<primary-checkout>/artifacts/<releaseKind>/<commit>/target/
```

The kind-level `build-info.json` is a pointer to that immutable directory.
Useful files are normally found at:

```text
artifacts/main/build-info.json
artifacts/main/<commit>/build-info.json
artifacts/main/<commit>/target/release/vellum-proxy-desktop.exe
artifacts/main/<commit>/target/release/bundle/nsis/*-setup.exe
artifacts/development/<commit>/target/release/vellum-proxy-desktop.exe
```

`build-info.json` records the source ref, full commit, `origin/main` commit,
clean status, release kind, build time, version, executable SHA-256,
installer SHA-256, and the Remote Manager payload identity described above.
A development build never writes under `artifacts/main/`.

`build:local-release -Resume` is refused unless the cached proxy image
fingerprint already matches the current source tree. `build:main` and
`build:local-release -Mode stage-only` never pass `-Resume`. Fresh release
builds do not pass `-Resume`.

```powershell
pnpm run test:build-remote
```

That script is the fail-closed gate for missing, stale, and mismatched
remote payloads. It also asserts `build:main` stages the payload before
`pnpm run build`.

### Automatic Codex Desktop send-button repair

Vellum implements this repair natively in
`src-tauri/src/enhanced_runtime/steer_repair.rs` (the historical module name).
It repairs general new-message submission, with no separate setting or Node
requirement. Vellum's managed restart automatically prepares and selects the
verified repair copy, independently of Proxy and quota-pool settings. A copy
is launched directly even without a bridge; MSIX activation would reopen the
unmodified installed app. Running turns retain the existing safe restart guard.
Legacy repair preferences are ignored. Upstream errors remain authoritative
when the selected account has no allowance.

Copies are staged in an owned temporary directory and published only after
exact executable, archive header, and renderer hashes verify. An existing
invalid copy is not overwritten. The repair never blocks a restart: preparation
errors (disk full, a corrupt existing copy) and unsupported versions launch the
unmodified installed app instead. When Desktop is running from a copy whose
original app was removed by an update, the restart relaunches that copy.
Process discovery and bridge-parent verification recognize a repaired copy by
its pinned hashes; the verdict is cached per file size and mtime, because
status polling sees every ChatGPT.exe process.

A copy runs without MSIX package identity, so it would not see the Store app's
virtualized `%APPDATA%\Codex`. When the copy came from a Store install, the
launch sets `CODEX_ELECTRON_USER_DATA_PATH` to
`%LOCALAPPDATA%\Packages\<family>\LocalCache\Roaming\Codex`, the profile the
installed app actually uses.
The command-line scripts below remain diagnostic tools.

The audited Windows profiles are 26.928.2636, 26.928.4866, and 26.930.2377.
Each has separate
original/repaired executable, renderer, and archive-header pins and its own
copy directory. An app update therefore cannot accidentally reuse an older
renderer patch. These builds can disable the composer based on the native login's
`/wham/usage`, even while Vellum's quota pool can continue a running turn.
The public Codex repository does not contain this Desktop composer.

`scripts/codex-steer-repair.mjs` remains a diagnostic copier for the older
26.928.2636 profile. The native repair handles both audited profiles and changes
only the composer's native-login and Luna Reserve
quota-disable expressions,
retains the reactive subscription, and updates the ASAR entry integrity and
the native executable's embedded ASAR header hash. Account authentication,
quota banners, other send restrictions, provider routing, and Vellum pool
gates are unchanged. This does not grant upstream quota.

The current-profile ordinary-send regression uses original renderer bytes and
the renderer exported by the ignored Rust native-copy integration test via
`VELLUM_SEND_REPAIR_RENDERER_OUTPUT` (a new output file). Run
`node --test scripts/codex-send-repair.test.mjs` with
`VELLUM_SEND_ORIGINAL_RENDERER` and `VELLUM_SEND_REPAIRED_RENDERER` pointing to
those files. It verifies an idle composer's Send button remains clickable when
either login or Reserve quota is exhausted, without removing caller disable
conditions. Without the artifacts this installed-app test is skipped.

On macOS, `src-tauri/src/enhanced_runtime/macos_send_repair.rs` handles the
audited arm64 build 26.930.21537. The managed restart prepares a separate
`enhanced-runtime/send-repair-macos/<version>/ChatGPT.app` copy and launches
that exact bundle using `open -a`, with the existing bridge environment and
restart guard. Process discovery and bridge adoption recognize verified copies.
`ditto` preserves framework symlinks and permissions. The repair updates the
renderer, ASAR header, Info.plist hash, and Electron Framework's embedded
integrity-dictionary digest; integrity enforcement remains enabled. Original
and repaired executable/framework hashes, the app resource seal, and renderer
hashes must all pass before publication. Unsupported or invalid copies fall
back to the installed app without blocking a restart.

The Mac copy uses local ad-hoc signing. Team-bound application groups, push
and shared-keychain entitlements cannot be retained by that signer. Native
keychain/notification integrations may therefore differ, and require live
account validation before deployment. The installed notarized app stays
untouched. Isolated startup validation uses a separate Electron profile and
CODEX_HOME; it does not send real account requests or stop the user's app.
The ignored native-copy test requires `VELLUM_MAC_SEND_TEST_ROOT` and can
export renderer bytes through `VELLUM_SEND_REPAIR_RENDERER_OUTPUT` for the
ordinary-send regression above.

The Windows copied executable loses its original Authenticode signature. The installed
MSIX is untouched. Unsupported versions, asset hashes, and existing output
directories are rejected. This is a local workaround, not an officially
signed Desktop update; app updates require a newly verified patch.

Prepare the copy, adjusting the installed version path if necessary (an
unsupported build will fail before copying):

```powershell
node scripts/codex-steer-repair.mjs `
  'C:/Program Files/WindowsApps/OpenAI.Codex_26.928.2636.0_x64__2p2nqsd0c76g0/app' `
  "$env:LOCALAPPDATA/vellum/codex-steer-repair/26.928.2636-native"
node --test scripts/codex-steer-repair.test.mjs
```

Enable Vellum's proxy and quota pool. Finish running Desktop turns, then close
Codex Desktop and launch the copy:

```powershell
pwsh -NoProfile -File scripts/launch-codex-steer-repair.ps1 `
  -RepairDirectory "$env:LOCALAPPDATA/vellum/codex-steer-repair/26.928.2636-native"
```

The launcher verifies the patched archive and native executable, enabled pool,
and current bridge lease / launch manifest. It refuses to start while Desktop
is running and never stops a process. Bridge readiness is not required before
launch: Desktop starts its bridge child. It inherits the verified
`CODEX_CLI_PATH` only for this launch and uses the default Desktop profile.
`-CheckOnly` checks prerequisites without opening the application.

To revert, close the copy and launch the original Desktop shortcut. No account
or profile restoration is needed. Isolated startup and source-level tests do
not establish an authenticated, exhausted-account Steer round trip; verify
that scenario after activating the copy.
