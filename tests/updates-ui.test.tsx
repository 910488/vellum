import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import i18n from "i18next";
import "@/i18n";
import { UpdateCards } from "@/components/UpdateCards";
import { UpdateIndicator } from "@/components/UpdateIndicator";
import { Rail } from "@/components/Rail";
import { api } from "@/lib/api";
import { attention, headline, type SystemStatus } from "@/lib/status";
import { vellumUpdateState } from "@/lib/vellumUpdate";
import type { LayerStatus, Overview, ProxyStatus, RuntimeStatus, UpdateStatusSnapshot } from "@/types";
import statusBarSource from "../src/components/StatusBar.tsx?raw";
import settingsSource from "../src/screens/Settings.tsx?raw";
import appSource from "../src/App.tsx?raw";

vi.mock("@/lib/api", () => ({
  api: {
    setUpdatePreferences: vi.fn(),
    getUpdateStatus: vi.fn(),
    checkUpdates: vi.fn(),
    downloadUpdate: vi.fn(),
    applyUpdate: vi.fn(),
    restartToApplyDesktopUpdate: vi.fn(),
    updateVellum: vi.fn(),
    restartToUpdate: vi.fn(),
    cancelScheduledRestart: vi.fn(),
    cancelUpdateDownload: vi.fn(),
    rollbackUpdate: vi.fn(),
  },
}));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("update icon", () => {
  it("opens the panel and shows the download progress", async () => {
    await i18n.changeLanguage("en");
    const open = vi.fn();
    const { container, rerender } = render(<UpdateIndicator state={{ kind: "downloading", version: "0.3.1", percent: 62, bytes: 110_360_000, total: 178_000_000 }} onClick={open} />);
    const button = screen.getByRole("button", { name: /62/ });
    expect(button.title).toContain("62");
    expect(container.querySelector(".update-indicator__progress")?.getAttribute("stroke-dashoffset")).toBe("38");
    fireEvent.click(button);
    expect(open).toHaveBeenCalledOnce();
    for (const state of [
      { kind: "ready", version: "0.3.1" },
      { kind: "installing", version: "0.3.1" },
      { kind: "failed", version: "0.3.1", reason: "desktopInstallIncomplete" },
    ] as const) {
      rerender(<UpdateIndicator state={state} onClick={open} />);
      expect(screen.getByRole("button").getAttribute("aria-label")).not.toContain("settings.page");
    }
    // A finished update is not a pending task: no lingering checkmark.
    rerender(<UpdateIndicator state={{ kind: "updated", version: "0.3.1" }} onClick={open} />);
    expect(screen.queryByRole("button")).toBeNull();
    rerender(<UpdateIndicator state={{ kind: "current", checkedAt: null }} onClick={open} />);
    expect(screen.queryByRole("button")).toBeNull();
    expect(container.querySelector(".update-indicator-slot")).not.toBeNull();
  });
});

const layer = (component: LayerStatus["component"], patch: Partial<LayerStatus> = {}): LayerStatus => ({
  component,
  currentVersion: "0.2.9",
  availableVersion: "0.3.0",
  stagedVersion: null,
  channel: "stable",
  phase: "available",
  applyCondition: "download",
  releaseNotes: "notes",
  failureReason: null,
  operationId: "op",
  targetVersion: "0.3.0",
  downloadBytes: 0,
  downloadTotal: 1,
  liveAutoUpdate: false,
  ...patch,
});

const snapshot = (patch: Partial<UpdateStatusSnapshot> = {}): UpdateStatusSnapshot => ({
  desktop: layer("desktop"),
  preferences: { channel: "stable", autoCheck: true, autoDownload: true },
  liveAutoUpdate: false,
  attention: "available",
  checkedAt: null,
  restartSchedule: null,
  ...patch,
});

/** A signed build with nothing going on. */
const live = (patch: Partial<UpdateStatusSnapshot> = {}): UpdateStatusSnapshot =>
  snapshot({
    liveAutoUpdate: true,
    desktop: layer("desktop", { liveAutoUpdate: true, phase: "idle", availableVersion: null, targetVersion: null }),
    ...patch,
  });

const panel = (current: UpdateStatusSnapshot, onChanged: (next: UpdateStatusSnapshot) => void = () => undefined) =>
  render(<UpdateCards snapshot={current} onChanged={onChanged} />);

const proxy = (): ProxyStatus => ({
  running: true,
  baseUrl: "http://127.0.0.1:8118",
  catalogPath: null,
  codexManaged: true,
  lastError: null,
  notice: null,
});

const runtime = (patch: Partial<RuntimeStatus> = {}): RuntimeStatus => ({
  proxyRunning: true,
  codexManaged: true,
  activeRequests: 0,
  draining: false,
  restartRequired: false,
  restartReasons: [],
  liveApplied: [],
  activeCatalogVersion: null,
  ...patch,
});

const overview = (): Overview => ({
  route: null,
  lastSuccessfulRoute: null,
  quota: null,
  usage: { usedTokens: 0, windowTokens: 1, turns: 0, providerTotalTokens: 0, trend: [], compacted: false },
  health: { pooled: true, connections: 1, firstByteMs: null, reasoningVisible: true, historyRetentionDays: 30 },
});

const status = (patch: Partial<SystemStatus> = {}): SystemStatus => ({
  proxy: proxy(),
  runtime: runtime(),
  overview: overview(),
  updates: snapshot(),
  ...patch,
});

describe("the update state the panel shows", () => {
  it("shows the download in bytes", () => {
    const downloading = live({
      desktop: layer("desktop", { liveAutoUpdate: true, phase: "downloading", downloadBytes: 50_000_000, downloadTotal: 100_000_000 }),
    });
    expect(vellumUpdateState(downloading, { checking: false }))
      .toEqual({ kind: "downloading", version: "0.3.0", percent: 50, bytes: 50_000_000, total: 100_000_000 });
    panel(downloading);
    expect(screen.getByRole("progressbar")).toBeTruthy();
    expect(screen.getByText("50.0 MB / 100.0 MB")).toBeTruthy();
  });

  it("shows installation and completion", () => {
    expect(vellumUpdateState(live({ desktop: layer("desktop", { phase: "applying", stagedVersion: "0.3.0" }) }), { checking: false }))
      .toEqual({ kind: "installing", version: "0.3.0" });
    expect(vellumUpdateState(live({ desktop: layer("desktop", { phase: "applied", currentVersion: "0.3.0" }) }), { checking: false }))
      .toEqual({ kind: "updated", version: "0.3.0" });
  });

  it("keeps incomplete installation visible and repairs using the cached installer", async () => {
    const failed = live({ desktop: layer("desktop", { phase: "failed", stagedVersion: "0.3.0", failureReason: "desktopInstallIncomplete" }) });
    expect(vellumUpdateState(failed, { checking: true })).toMatchObject({ kind: "failed", reason: "desktopInstallIncomplete" });
    vi.mocked(api.restartToUpdate).mockResolvedValue("scheduled");
    vi.mocked(api.getUpdateStatus).mockResolvedValue(failed);
    panel(failed);
    fireEvent.click(screen.getByRole("button", { name: /快取|缓存|cached|キャッシュ/ }));
    await waitFor(() => expect(api.restartToUpdate).toHaveBeenCalledOnce());
    expect(api.updateVellum).not.toHaveBeenCalled();
  });

  it("cannot update itself without a signing key, whatever the update phase says", () => {
    expect(vellumUpdateState(snapshot(), { checking: false })).toEqual({ kind: "unsigned" });
  });

  it("follows the desktop layer from available to ready", () => {
    const available = live({ desktop: layer("desktop", { liveAutoUpdate: true }) });
    expect(vellumUpdateState(available, { checking: false })).toEqual({ kind: "available", version: "0.3.0" });
    const ready = live({
      desktop: layer("desktop", { liveAutoUpdate: true, phase: "waitingForRestart", stagedVersion: "0.3.0" }),
    });
    expect(vellumUpdateState(ready, { checking: false })).toEqual({ kind: "ready", version: "0.3.0" });
  });

  it("puts a scheduled restart ahead of everything but the signing key", () => {
    const state = vellumUpdateState(
      live({
        desktop: layer("desktop", { liveAutoUpdate: true, phase: "waitingForRestart", stagedVersion: "0.3.0" }),
        restartSchedule: { version: "0.3.0", openTurns: 2, activeRequests: 1, since: 1 },
      }),
      { checking: true },
    );
    expect(state).toEqual({ kind: "scheduled", version: "0.3.0", turns: 2, requests: 1 });
  });

  it("says when it last looked", () => {
    expect(vellumUpdateState(live({ checkedAt: 1_760_000_000 }), { checking: false })).toEqual({
      kind: "current",
      checkedAt: new Date(1_760_000_000_000).toISOString(),
    });
  });
});

describe("update panel", () => {
  it("points an unsigned build at the downloads page and locks its switches", async () => {
    await i18n.changeLanguage("en");
    panel(snapshot());
    expect(screen.getByRole("button", { name: "Open downloads" })).toBeTruthy();
    const switches = screen.getAllByRole("switch");
    expect(switches).toHaveLength(2);
    for (const toggle of switches) {
      expect((toggle as HTMLButtonElement).disabled).toBe(true);
    }
    expect(screen.queryByText(/Experimental/)).toBeNull();
  });

  it("is mounted globally instead of becoming a Settings card or real screen", () => {
    expect(settingsSource).not.toMatch(/UpdateCards/);
    expect(appSource).toMatch(/<UpdatePanel/);
    expect(appSource).toMatch(/onOpenUpdates/);
  });

  it("downloads during the check when automatic updates are on", async () => {
    await i18n.changeLanguage("en");
    vi.mocked(api.updateVellum).mockResolvedValue(live());
    panel(live());
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() => expect(api.updateVellum).toHaveBeenCalledTimes(1));
    expect(api.checkUpdates).not.toHaveBeenCalled();
  });

  it("only checks when automatic updates are off, and downloads on request", async () => {
    await i18n.changeLanguage("en");
    const manual = live({
      preferences: { channel: "stable", autoCheck: false, autoDownload: false },
    });
    vi.mocked(api.checkUpdates).mockResolvedValue(manual);
    vi.mocked(api.updateVellum).mockResolvedValue(manual);
    const view = panel(manual);
    fireEvent.click(screen.getByRole("button", { name: "Check for updates" }));
    await waitFor(() => expect(api.checkUpdates).toHaveBeenCalledTimes(1));
    expect(api.updateVellum).not.toHaveBeenCalled();

    view.rerender(
      <UpdateCards
        snapshot={{ ...manual, desktop: layer("desktop", { liveAutoUpdate: true }) }}
        onChanged={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole("button", { name: "Download and update" }));
    await waitFor(() => expect(api.updateVellum).toHaveBeenCalledTimes(1));
  });

  it("turns both backend switches with the one automatic-updates switch", async () => {
    await i18n.changeLanguage("en");
    vi.mocked(api.setUpdatePreferences).mockResolvedValue({
      channel: "stable",
      autoCheck: false,
      autoDownload: false,
    });
    vi.mocked(api.getUpdateStatus).mockResolvedValue(live());
    panel(live());
    fireEvent.click(screen.getByRole("switch", { name: "Automatic updates" }));
    await waitFor(() =>
      expect(api.setUpdatePreferences).toHaveBeenCalledWith({ autoCheck: false, autoDownload: false }),
    );
  });

  it("schedules the restart while work is running and can take it back", async () => {
    await i18n.changeLanguage("en");
    const ready = live({
      desktop: layer("desktop", { liveAutoUpdate: true, phase: "waitingForRestart", stagedVersion: "0.3.0" }),
    });
    const scheduled = { ...ready, restartSchedule: { version: "0.3.0", openTurns: 1, activeRequests: 0, since: 1 } };
    vi.mocked(api.restartToUpdate).mockResolvedValue("scheduled");
    vi.mocked(api.getUpdateStatus).mockResolvedValue(scheduled);
    const changed = vi.fn();
    const view = panel(ready, changed);

    fireEvent.click(screen.getByRole("button", { name: "Restart and update now" }));
    await waitFor(() => expect(changed).toHaveBeenCalledWith(scheduled));
    // The old command refuses while a turn runs; the panel must not use it.
    expect(api.restartToApplyDesktopUpdate).not.toHaveBeenCalled();

    view.rerender(<UpdateCards snapshot={scheduled} onChanged={changed} />);
    expect(screen.getByTestId("vellum-update").textContent).toContain("1 Codex conversation");
    vi.mocked(api.cancelScheduledRestart).mockResolvedValue(true);
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(api.cancelScheduledRestart).toHaveBeenCalledTimes(1));
  });

  it("explains a refused action instead of showing the reason code", async () => {
    await i18n.changeLanguage("en");
    vi.mocked(api.restartToUpdate).mockRejectedValueOnce(new Error("nothingStaged"));
    vi.mocked(api.getUpdateStatus).mockResolvedValue(live());
    panel(live({ desktop: layer("desktop", { liveAutoUpdate: true, phase: "staged", stagedVersion: "0.3.0" }) }));
    fireEvent.click(screen.getByRole("button", { name: "Restart and update now" }));
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain("There is no downloaded update to install.");
    expect(alert.textContent).not.toContain("nothingStaged");
  });

  it("opens the release notes in place", async () => {
    await i18n.changeLanguage("en");
    panel(live({ desktop: layer("desktop", { liveAutoUpdate: true, releaseNotes: "Faster routing" }) }));
    expect(screen.queryByText("Faster routing")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Release notes" }));
    expect(screen.getByText("Faster routing")).toBeTruthy();
  });

  it("opens updates from a tab-like rail action without navigating", async () => {
    await i18n.changeLanguage("en");
    const navigate = vi.fn();
    const openUpdates = vi.fn();
    render(
      <Rail
        active="today"
        onNavigate={navigate}
        onOpenUpdates={openUpdates}
        attention={{}}
        updateAttention
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /Updates/ }));
    expect(openUpdates).toHaveBeenCalledTimes(1);
    expect(navigate).not.toHaveBeenCalled();
  });
});

describe("update attention vs models badge", () => {
  it("header states distinguish available, idle, restart, and failed", () => {
    expect(headline(status({ updates: snapshot({ attention: "available" }) })).updateAttention).toBe("available");
    expect(headline(status({ updates: snapshot({ attention: "waitingIdle" }) })).updateAttention).toBe("waitingIdle");
    expect(headline(status({ updates: snapshot({ attention: "waitingRestart" }) })).updateAttention).toBe("waitingRestart");
    expect(headline(status({ updates: snapshot({ attention: "failed" }) })).updateAttention).toBe("failed");
    expect(statusBarSource).toMatch(/UpdateIndicator/);
    expect(statusBarSource).toMatch(/onOpenUpdates/);
  });

  it("does not increment models for a ready desktop update", () => {
    const withUpdates = status({
      runtime: runtime({
        restartRequired: true,
        restartReasons: [{ code: "desktopUpdateReady", params: {} }],
      }),
      updates: snapshot({ attention: "waitingRestart" }),
    });
    expect(attention(withUpdates).models).toBeUndefined();
    expect(attention(withUpdates).settings).toBeUndefined();
  });

  it("still badges models for catalog/runtime apply reasons", () => {
    const needsRestart = status({
      runtime: runtime({ restartRequired: true, restartReasons: [{ code: "catalogRestored", params: {} }] }),
      updates: snapshot({ attention: "none" }),
    });
    expect(attention(needsRestart).models).toBe(1);
    expect(attention(needsRestart).settings).toBeUndefined();
  });
});
