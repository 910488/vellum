import { describe, expect, it } from "vitest";
import packageSource from "../package.json?raw";
import sidecarBuildSource from "../scripts/build-sidecar.mjs?raw";
import tauriConfigSource from "../src-tauri/tauri.conf.json?raw";

describe("development builds pin the sidecar bytes they execute", () => {
  it("stages the debug sidecar before Tauri compiles the development host", () => {
    const packageJson = JSON.parse(packageSource) as { scripts: Record<string, string> };
    const tauriConfig = JSON.parse(tauriConfigSource) as {
      build: { beforeDevCommand: string; beforeBuildCommand: string };
    };
    expect(packageJson.scripts["build:sidecar:dev"]).toContain("--profile=debug");
    expect(tauriConfig.build.beforeDevCommand).toMatch(/^pnpm run build:sidecar:dev &&/);
    expect(tauriConfig.build.beforeBuildCommand).toContain("pnpm run build:sidecar");
    expect(sidecarBuildSource).toContain("stageUnchangedSkip(built, staged)");
  });
});
