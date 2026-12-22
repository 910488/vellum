import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";

describe("manifest source provenance", () => {
  it("uses checkout HEAD despite a moving source branch and unrelated GITHUB_SHA", () => {
    const root = mkdtempSync(path.join(tmpdir(), "vellum-release-source-"));
    const script = path.resolve("scripts/write-update-manifest.mjs");
    const git = (...args: string[]) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
    try {
      git("init", "-b", "source");
      git("config", "user.name", "Release fixture");
      git("config", "user.email", "fixture@example.invalid");
      writeFileSync(path.join(root, "fixture.txt"), "build source");
      git("add", "fixture.txt");
      git("commit", "-m", "fixture: pinned build source");
      const pinned = git("rev-parse", "HEAD");
      writeFileSync(path.join(root, "fixture.txt"), "branch moved during build");
      git("add", "fixture.txt");
      git("commit", "-m", "fixture: later branch commit");
      const later = git("rev-parse", "HEAD");
      git("checkout", "--detach", pinned);
      const assets = path.join(root, "assets");
      mkdirSync(assets);
      writeFileSync(path.join(assets, "Vellum_windows_x64-setup.exe"), "fixture binary");
      const env = { ...process.env, COMPONENT: "desktop", TAG: "desktop-v0.3.1", ASSET_DIR: assets,
        VELLUM_UPDATE_KEY_ID: "fixture-only", GITHUB_SHA: later, SOURCE_SHA: pinned };
      execFileSync(process.execPath, [script], { cwd: root, env, stdio: "pipe" });
      const manifest = JSON.parse(readFileSync(path.join(root, "update-manifest.json"), "utf8"));
      expect(manifest.sourceCommit).toBe(pinned);
      expect(manifest.sourceCommit).not.toBe(later);
      expect(() => execFileSync(process.execPath, [script], { cwd: root,
        env: { ...env, SOURCE_SHA: later }, stdio: "pipe" })).toThrow();
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
