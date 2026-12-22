// Builds the stdio App Server bridge and stages it for bundling.
//
// `CODEX_CLI_PATH` has to point at a real, standalone executable that ships
// with Vellum — Codex Desktop starts it directly, so it cannot be a mode flag
// on the main app. It is staged into `src-tauri/binaries/` and bundled as a
// resource, which is where `packaged_bridge_executable()` looks at runtime.
//
// Bundling as a resource rather than a Tauri `externalBin` is deliberate:
// `externalBin` is validated by `tauri-build`, so a missing sidecar would break
// every plain `cargo build` — including the one this script uses to produce it.
//
// Run from both `beforeDevCommand` and `beforeBuildCommand`, so the file exists
// before `build.rs` records its SHA-256 into the host and, for release, before
// the bundler picks it up.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { stageUnchangedSkip } from "./stage-unchanged.mjs";

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const profileArgument = process.argv
  .slice(2)
  .find((argument) => argument.startsWith("--profile="))
  ?.slice("--profile=".length);
const profile = profileArgument ?? process.env.VELLUM_SIDECAR_PROFILE ?? "release";
if (profile !== "debug" && profile !== "release") {
  throw new Error(`unsupported sidecar profile: ${profile}`);
}
const binaryName = "vellum-codex-app-server";

function hostTriple() {
  const output = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const line = output.split("\n").find((value) => value.startsWith("host:"));
  if (!line) {
    throw new Error("cannot determine the host target triple from `rustc -vV`");
  }
  return line.replace("host:", "").trim();
}

const targetTriple = hostTriple();
const suffix = targetTriple.includes("windows") ? ".exe" : "";
const isolatedTarget = join(root, "target", "sidecar-build");
// The Tauri CLI exports its merged bundle configuration while running
// `beforeBuildCommand`. This Cargo invocation compiles the bridge, which
// depends on the Vellum library and therefore runs Vellum's build script too.
// Letting that nested build inherit TAURI_CONFIG makes tauri-build validate
// the Desktop-only resource glob before this script has staged the bridge it
// points at, creating a clean-checkout bootstrap cycle.
const cargoEnvironment = { ...process.env, CARGO_TARGET_DIR: isolatedTarget };
delete cargoEnvironment.TAURI_CONFIG;

execFileSync(
  "cargo",
  [
    "build",
    ...(profile === "release" ? ["--release"] : []),
    "-p",
    "vellum-codex-app-server",
    "--bin",
    binaryName,
  ],
  {
    stdio: "inherit",
    cwd: root,
    env: cargoEnvironment,
  },
);

const built = join(isolatedTarget, profile, `${binaryName}${suffix}`);
const digest = createHash("sha256").update(readFileSync(built)).digest("hex");
const relativeStaged =
  profile === "debug"
    ? `binaries/dev/${binaryName}-${digest}${suffix}`
    : `binaries/${binaryName}${suffix}`;
const staged = join(root, "src-tauri", relativeStaged);
mkdirSync(dirname(staged), { recursive: true });
stageUnchangedSkip(built, staged);
if (profile === "debug") {
  writeFileSync(
    join(root, "src-tauri", "binaries", "vellum-codex-app-server.dev-path"),
    `${relativeStaged.replaceAll("\\", "/")}\n`,
    "utf8",
  );
}
console.log(`sidecar staged: ${staged}`);
console.log(`sidecar profile: ${profile}`);
console.log(`sidecar sha256: ${digest}`);

await stageRelay();

// Stages the Remote Control relay the bridge starts for phone sessions.
//
// It is published in the release archive that `enhanced-runtime.lock.json`
// pins, together with a Codex build that Vellum does not ship. Only the relay
// is taken out of that archive.
//
// `VELLUM_RELAY_DIR` names a directory with a locally built relay and replaces
// the download. A debug build never downloads: without that variable it keeps
// whatever relay an earlier run staged, or runs without one.
async function stageRelay() {
  removeUnbundledExecutables();
  const relayName = `vellum-codex-relay${suffix}`;
  const local = process.env.VELLUM_RELAY_DIR;
  const debug = profile === "debug";
  if (debug && !local) {
    console.log("Remote Control relay: VELLUM_RELAY_DIR is not set; nothing new staged");
    return;
  }
  const source = local ?? (await downloadPinnedArchive());
  const relay = join(source, relayName);
  if (!existsSync(relay)) {
    throw new Error(`Remote Control relay missing from ${source}`);
  }
  const digest = sha256(relay);
  const relative = debug
    ? `binaries/dev/vellum-codex-relay-${digest}${suffix}`
    : `binaries/${relayName}`;
  const staged = join(root, "src-tauri", relative);
  mkdirSync(dirname(staged), { recursive: true });
  stageUnchangedSkip(relay, staged);
  if (debug) {
    writeFileSync(
      join(root, "src-tauri", "binaries", "vellum-codex-relay.dev-path"),
      `${relative}\n`,
      "utf8",
    );
  }
  console.log(`Remote Control relay staged: ${staged}`);
  console.log(`Remote Control relay sha256: ${digest}`);
}

// `tauri.conf.json` bundles `binaries/*`, so an executable an earlier checkout
// staged there would end up in the installer.
function removeUnbundledExecutables() {
  for (const name of [
    `vellum-enhanced-codex${suffix}`,
    "vellum-enhanced-codex.dev-path",
    `codex-windows-sandbox-setup${suffix}`,
    `codex-command-runner${suffix}`,
    `codex-code-mode-host${suffix}`,
  ]) {
    rmSync(join(root, "src-tauri", "binaries", name), { force: true });
  }
}

function sha256(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

// The Windows archive is a zip, which only bsdtar reads, and a Git for Windows
// shell puts GNU tar on PATH ahead of the copy Windows ships. GNU tar also
// reads the leading `C:` of an absolute path as a remote host. Name the system
// binary rather than trusting whatever PATH order the build happens to run
// under.
function bsdtar() {
  if (process.platform !== "win32") {
    return "tar";
  }
  const system = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
  return existsSync(system) ? system : "tar";
}

// Returns a directory holding the pinned archive's contents. The verified
// archive itself is what stays cached, so every build checks the bytes it is
// about to unpack against the pin.
async function downloadPinnedArchive() {
  const lock = JSON.parse(readFileSync(join(root, "enhanced-runtime.lock.json"), "utf8"));
  const { sourceRepository: repository, enhancedCodexCommit: commit } = lock;
  const { archiveName, archiveSha256: expected } = lock.artifacts?.[targetTriple] ?? {};
  if (!repository || !commit || !archiveName || !expected) {
    throw new Error(`enhanced-runtime.lock.json has no complete relay pin for ${targetTriple}`);
  }

  const cache = join(root, "target", "enhanced-runtime", commit, targetTriple);
  const archive = join(cache, archiveName);
  mkdirSync(cache, { recursive: true });
  if (existsSync(archive) && `sha256:${sha256(archive)}` === expected) {
    console.log(`Remote Control relay archive cache hit: ${archive}`);
  } else {
    const url = `${repository}/releases/download/vellum-core-${commit}/${archiveName}`;
    console.log(`downloading the Remote Control relay archive: ${url}`);
    const response = await fetch(url, { redirect: "follow" });
    if (!response.ok) {
      throw new Error(
        `download of the Remote Control relay archive failed: HTTP ${response.status} ${response.statusText}`,
      );
    }
    const bytes = Buffer.from(await response.arrayBuffer());
    const actual = `sha256:${createHash("sha256").update(bytes).digest("hex")}`;
    if (actual !== expected) {
      throw new Error(
        `Remote Control relay archive does not match the pinned artifact\n  expected ${expected}\n  got      ${actual}\n  from     ${url}`,
      );
    }
    const temporary = `${archive}.tmp-${process.pid}`;
    writeFileSync(temporary, bytes);
    renameSync(temporary, archive);
  }

  const contents = join(cache, "contents");
  rmSync(contents, { recursive: true, force: true });
  mkdirSync(contents);
  // The archive is passed relative to the working directory: a repository
  // checked out under a path the active ANSI code page cannot encode reaches a
  // non-Unicode `tar.exe` as mojibake if it arrives in argv.
  execFileSync(bsdtar(), ["-xf", `../${archiveName}`], { cwd: contents, stdio: "inherit" });
  return contents;
}
