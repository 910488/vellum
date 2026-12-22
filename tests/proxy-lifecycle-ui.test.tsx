import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import i18n from "i18next";
import "@/i18n";
import { App } from "@/App";
import { shouldApplyProxyLifecycle } from "@/lib/proxyLifecycle";
import { IDLE_AFTER_MS } from "@/lib/presence";
import { Today } from "@/screens/Today";
import type { DesktopBridgeStatus, Overview, ProxyStatus, RuntimeStatus } from "@/types";

const apiMocks = vi.hoisted(() => ({
  startProxy: vi.fn(),
  stopProxyAndRestore: vi.fn(),
  getProviderOverviews: vi.fn(),
  listRoutes: vi.fn(),
  listSessions: vi.fn(),
  listModelRoutes: vi.fn(),
  getContextBudget: vi.fn(),
  refreshQuota: vi.fn(),
  getProxyStatus: vi.fn(),
  getRuntimeStatus: vi.fn(),
  getDesktopBridgeStatus: vi.fn(),
  getOverview: vi.fn(),
  getUpdateStatus: vi.fn(),
  listCatalogVersions: vi.fn(),
  getWebSearchSettings: vi.fn(),
  subscribeProxyLifecycle: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ api: apiMocks, recordInvokeResult: vi.fn() }));

/* The switcher has its own tests; here only where Today puts it matters. */
const switcher = vi.hoisted(() => ({ mounts: 0, onRefreshed: null as null | (() => void) }));
vi.mock("@/components/AccountSwitcher", async () => {
  const { useEffect } = await import("react");
  return {
    AccountSwitcher: ({ onRefreshed }: { onRefreshed?: () => void }) => {
      switcher.onRefreshed = onRefreshed ?? null;
      useEffect(() => { switcher.mounts += 1; }, []);
      return <section data-testid="account-switcher" />;
    },
  };
});

const stopped: ProxyStatus = {
  running: false,
  baseUrl: "http://127.0.0.1:15721/v1",
  catalogPath: null,
  codexManaged: false,
  lastError: null,
  notice: null,
  phase: "stopped",
  operationId: null,
  generation: 0,
  stage: null,
  stageElapsedMs: null,
};

const running: ProxyStatus = {
  ...stopped,
  running: true,
  catalogPath: "catalog.json",
  codexManaged: true,
  phase: "running",
  generation: 1,
  operationId: "op_1",
};

const overview: Overview = {
  route: null,
  lastSuccessfulRoute: null,
  quota: null,
  usage: {
    usedTokens: 0,
    windowTokens: 128000,
    turns: 0,
    providerTotalTokens: 0,
    trend: [],
    compacted: false,
  },
  health: {
    pooled: true,
    connections: 0,
    firstByteMs: null,
    reasoningVisible: true,
    historyRetentionDays: 30,
  },
};

describe("proxy lifecycle button state", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
  });

  beforeEach(() => {
    apiMocks.getProviderOverviews.mockResolvedValue([]);
    apiMocks.listRoutes.mockResolvedValue([]);
    apiMocks.listSessions.mockResolvedValue([]);
    apiMocks.listModelRoutes.mockResolvedValue([]);
    apiMocks.startProxy.mockResolvedValue(running);
    apiMocks.stopProxyAndRestore.mockResolvedValue(stopped);
    apiMocks.subscribeProxyLifecycle.mockResolvedValue(() => undefined);
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("says loading, not 'no providers', until the first overview arrives", async () => {
    let resolveOverviews: ((value: unknown[]) => void) | null = null;
    apiMocks.getProviderOverviews.mockImplementation(
      () => new Promise((resolve) => { resolveOverviews = resolve; }),
    );
    render(
      <Today
        proxy={stopped}
        overview={overview}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={() => {}}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />,
    );
    await waitFor(() => expect(resolveOverviews).not.toBeNull());
    expect(screen.queryByText(i18n.t("today.providers.empty"))).toBeNull();
    expect(screen.queryByText(i18n.t("today.quota.noData"))).toBeNull();
    expect(screen.getAllByText(i18n.t("common.loading")).length).toBeGreaterThanOrEqual(2);
    resolveOverviews!([]);
    expect(await screen.findByText(i18n.t("today.providers.empty"))).not.toBeNull();
  });

  it("applies a lifecycle event on Today without polling getProxyStatus", async () => {
    let emitLifecycle: ((status: ProxyStatus) => void) | null = null;
    apiMocks.subscribeProxyLifecycle.mockImplementation(async (onStatus: (status: ProxyStatus) => void) => {
      emitLifecycle = onStatus;
      return () => {
        emitLifecycle = null;
      };
    });
    const onProxyChanged = vi.fn();
    render(
      <Today
        proxy={stopped}
        overview={overview}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={onProxyChanged}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />,
    );
    await waitFor(() => {
      if (!emitLifecycle) throw new Error("Today did not subscribe to lifecycle events");
    });
    emitLifecycle!({
      ...stopped,
      phase: "preparing",
      generation: 1,
      operationId: "op_1",
      stage: "discovery",
      stageElapsedMs: 9,
    });
    await waitFor(() => {
      const next = onProxyChanged.mock.calls[0]?.[0] as ProxyStatus | undefined;
      expect(next?.phase).toBe("preparing");
      expect(next?.stage).toBe("discovery");
      expect(next?.generation).toBe(1);
    });
    expect(apiMocks.getProxyStatus).not.toHaveBeenCalled();
  });

  it("commits the start command result on one click", async () => {
    const onProxyChanged = vi.fn();
    render(
      <Today
        proxy={stopped}
        overview={overview}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={onProxyChanged}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: i18n.t("today.proxy.start") }));
    await waitFor(() => expect(onProxyChanged).toHaveBeenCalledWith(running));
    expect(apiMocks.startProxy).toHaveBeenCalledTimes(1);
  });

  it("does not report a successful start as failed when dashboard refresh fails", async () => {
    apiMocks.getProviderOverviews.mockRejectedValue(new Error("overview down"));
    const onProxyChanged = vi.fn();
    render(
      <Today
        proxy={stopped}
        overview={overview}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={onProxyChanged}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: i18n.t("today.proxy.start") }));
    await waitFor(() => expect(onProxyChanged).toHaveBeenCalledWith(running));
    expect(await screen.findByText(/failed to refresh/i)).toBeTruthy();
  });

  it("offers the account switch before the overview is in, and keeps it mounted", async () => {
    switcher.mounts = 0;
    const page = (next: Overview | null) => (
      <Today
        proxy={running}
        overview={next}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={() => {}}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />
    );
    const { rerender } = render(page(null));
    expect(screen.getByTestId("account-switcher")).toBeTruthy();

    rerender(page(overview));
    expect(await screen.findByText(i18n.t("today.providers.empty"))).toBeTruthy();
    expect(screen.getByTestId("account-switcher")).toBeTruthy();
    expect(switcher.mounts).toBe(1);
  });

  it("finishes a refresh once both the page and the accounts are back", async () => {
    let finishPage: (value: unknown[]) => void = () => {};
    const onRefreshComplete = vi.fn();
    const page = (refreshVersion: number) => (
      <Today
        proxy={running}
        overview={overview}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={() => {}}
        refreshVersion={refreshVersion}
        onRefreshComplete={onRefreshComplete}
        active
      />
    );
    const { rerender } = render(page(0));
    await screen.findByText(i18n.t("today.providers.empty"));

    apiMocks.getProviderOverviews.mockImplementation(
      () => new Promise((resolve) => { finishPage = resolve; }),
    );
    rerender(page(1));
    act(() => switcher.onRefreshed?.());
    expect(onRefreshComplete).not.toHaveBeenCalled();

    await act(async () => finishPage([]));
    await waitFor(() => expect(onRefreshComplete).toHaveBeenCalledWith(1));
    expect(onRefreshComplete).toHaveBeenCalledTimes(1);
  });

  it("does not present the selected default model as one the user has used", async () => {
    render(
      <Today
        proxy={running}
        overview={{
          ...overview,
          route: {
            id: "opencode-zen",
            name: "OpenCode Zen",
            baseUrl: "https://opencode.ai/zen/v1",
            model: "muse-spark-1.3-contributor-free",
            wire: "responses",
            isCurrent: true,
            serverSideResume: false,
            streaming: true,
            reasoning: false,
            providerKind: "openAiCompatible",
            authKind: "bearer",
            enabled: true,
            models: ["muse-spark-1.3-contributor-free"],
            selectedModels: ["muse-spark-1.3-contributor-free"],
            contextWindow: null,
            modelCapabilities: [],
          },
        }}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={() => {}}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />,
    );

    expect(screen.getByRole("heading", { name: "No successful requests yet" })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: /muse-spark/i })).toBeNull();
  });

  it("presents the provider and model from the latest successful request", async () => {
    render(
      <Today
        proxy={running}
        overview={{
          ...overview,
          lastSuccessfulRoute: {
            routeId: "used-route",
            provider: "Actually used",
            model: "used-model",
            createdAt: 1_722_222_222,
          },
        }}
        onNavigate={() => {}}
        onChanged={() => {}}
        onProxyChanged={() => {}}
        refreshVersion={0}
        onRefreshComplete={() => {}}
        active
      />,
    );

    expect(screen.getByRole("heading", { name: "used-model · Actually used" })).toBeTruthy();
  });

  it("keeps the running boolean next to the phase enum", () => {
    expect(running.running).toBe(true);
    expect(running.phase).toBe("running");
    expect(stopped.running).toBe(false);
    expect(stopped.phase).toBe("stopped");
  });
});

describe("proxy lifecycle generation filter", () => {
  it("applies the same or newer generation and ignores stale events", () => {
    expect(shouldApplyProxyLifecycle(null, stopped)).toBe(true);
    expect(shouldApplyProxyLifecycle(stopped, { ...stopped, generation: 1, phase: "preparing" })).toBe(
      true,
    );
    expect(
      shouldApplyProxyLifecycle(
        { ...stopped, generation: 2, phase: "stopping" },
        { ...stopped, generation: 1, phase: "preparing", stage: "discovery" },
      ),
    ).toBe(false);
  });
});

const runtimeStopped: RuntimeStatus = {
  proxyRunning: false,
  codexManaged: false,
  activeRequests: 0,
  draining: false,
  restartRequired: false,
  restartReasons: [],
  liveApplied: [],
  activeCatalogVersion: null,
};

const bridgeIdle: DesktopBridgeStatus = {
  restartRequired: false,
  serving: false,
  bridgeState: null,
  bridgePid: null,
  officialChildPid: null,
  officialCodexExecutable: null,
  blockers: [],
};

describe("proxy lifecycle events reach the UI without a poll", () => {
  let emitLifecycle: ((status: ProxyStatus) => void) | null = null;

  beforeAll(async () => {
    await i18n.changeLanguage("en");
  });

  beforeEach(() => {
    emitLifecycle = null;
    apiMocks.getProviderOverviews.mockResolvedValue([]);
    apiMocks.listRoutes.mockResolvedValue([]);
    apiMocks.listSessions.mockResolvedValue([]);
    apiMocks.listModelRoutes.mockResolvedValue([]);
    apiMocks.getContextBudget.mockResolvedValue(null);
    apiMocks.getProxyStatus.mockResolvedValue(stopped);
    apiMocks.getRuntimeStatus.mockResolvedValue(runtimeStopped);
    apiMocks.getDesktopBridgeStatus.mockResolvedValue(bridgeIdle);
    apiMocks.getOverview.mockResolvedValue(overview);
    apiMocks.listCatalogVersions.mockResolvedValue([]);
    apiMocks.getWebSearchSettings.mockResolvedValue(null);
    apiMocks.getUpdateStatus.mockResolvedValue({
      desktop: { component: "desktop", currentVersion: "0.2.9", availableVersion: null, stagedVersion: null, channel: "stable", phase: "idle", applyCondition: "idle", releaseNotes: null, failureReason: null, operationId: null, targetVersion: null, downloadBytes: 0, downloadTotal: 0, liveAutoUpdate: false },
      preferences: { channel: "stable", autoCheck: true, autoDownload: true },
      liveAutoUpdate: false,
      attention: "none",
    });
    apiMocks.startProxy.mockResolvedValue(running);
    apiMocks.stopProxyAndRestore.mockResolvedValue(stopped);
    apiMocks.subscribeProxyLifecycle.mockImplementation(async (onStatus: (status: ProxyStatus) => void) => {
      emitLifecycle = onStatus;
      return () => {
        emitLifecycle = null;
      };
    });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("asks for a restart, with a reason, when only the Desktop bridge needs one", async () => {
    apiMocks.getProxyStatus.mockResolvedValue(running);
    apiMocks.getDesktopBridgeStatus.mockResolvedValue({ ...bridgeIdle, restartRequired: true });
    render(<App />);
    const pill = await screen.findByText(i18n.t("status.restartCodexRequired"));
    expect(pill.closest("[title]")?.getAttribute("title")).toBe(i18n.t("status.restartReasonBridge"));
  });

  it("opens each page at its own scroll position", async () => {
    render(<App />);
    const go = (id: string) => fireEvent.click(screen.getByRole("button", { name: new RegExp(`^${i18n.t(`navigation.${id}.label`)}`) }));
    const canvas = screen.getByRole("main");
    canvas.scrollTop = 640;
    go("settings");
    expect(canvas.scrollTop).toBe(0);
    canvas.scrollTop = 120;
    go("today");
    expect(canvas.scrollTop).toBe(640);
    go("settings");
    expect(canvas.scrollTop).toBe(120);
    await screen.findByRole("heading", { name: i18n.t("tabPolish.settingsTitle") });
  });

  it("shows preparing stages from events while the start command is still in flight", async () => {
    let resolveStart: (status: ProxyStatus) => void = () => undefined;
    apiMocks.startProxy.mockImplementation(
      () =>
        new Promise<ProxyStatus>((resolve) => {
          resolveStart = resolve;
        }),
    );
    render(<App />);
    const start = await screen.findByRole("button", { name: i18n.t("today.proxy.start") });
    await waitFor(() => expect(emitLifecycle).not.toBeNull());
    const polls = apiMocks.getProxyStatus.mock.calls.length;
    fireEvent.click(start);
    await waitFor(() => expect(apiMocks.startProxy).toHaveBeenCalledTimes(1));

    emitLifecycle?.({
      ...stopped,
      phase: "preparing",
      generation: 1,
      operationId: "op_1",
      stage: "discovery",
      stageElapsedMs: 8,
    });
    expect(await screen.findByText(/discovery/)).toBeTruthy();
    expect(screen.getByText(/8ms/)).toBeTruthy();
    expect(apiMocks.getProxyStatus.mock.calls.length).toBe(polls);
    expect(screen.queryByRole("button", { name: i18n.t("today.proxy.stopRestore") })).toBeNull();

    emitLifecycle?.({
      ...stopped,
      running: false,
      phase: "starting",
      generation: 1,
      operationId: "op_1",
      stage: "readiness",
      stageElapsedMs: 15,
    });
    expect(await screen.findByText(/readiness/)).toBeTruthy();
    resolveStart(running);
    await waitFor(() =>
      expect(screen.getByRole("button", { name: i18n.t("today.proxy.stopRestore") })).toBeTruthy(),
    );
  });

  it("updates preparing stage from an event without calling getProxyStatus again", async () => {
    render(<App />);
    await screen.findByRole("button", { name: i18n.t("today.proxy.start") });
    await waitFor(() => expect(emitLifecycle).not.toBeNull());
    const polls = apiMocks.getProxyStatus.mock.calls.length;
    expect(polls).toBeGreaterThan(0);

    emitLifecycle?.({
      ...stopped,
      phase: "preparing",
      generation: 1,
      operationId: "op_1",
      stage: "discovery",
      stageElapsedMs: 12,
    });

    expect(await screen.findByText(/discovery/)).toBeTruthy();
    expect(screen.getByText(/12ms/)).toBeTruthy();
    expect(apiMocks.getProxyStatus.mock.calls.length).toBe(polls);
  });

  it("ignores a superseded generation event", async () => {
    render(<App />);
    await screen.findByRole("button", { name: i18n.t("today.proxy.start") });
    await waitFor(() => expect(emitLifecycle).not.toBeNull());

    emitLifecycle?.({
      ...stopped,
      phase: "starting",
      generation: 2,
      operationId: "op_2",
      stage: "bind",
      stageElapsedMs: 4,
    });
    expect(await screen.findByText(/bind/)).toBeTruthy();

    emitLifecycle?.({
      ...stopped,
      phase: "preparing",
      generation: 1,
      operationId: "op_1",
      stage: "discovery",
      stageElapsedMs: 99,
    });

    expect(screen.getByText(/bind/)).toBeTruthy();
    expect(screen.queryByText(/discovery/)).toBeNull();
  });

  it("stops reading and animating while nobody is at a visible window", async () => {
    // A maximized window on an unattended Mac stays visible for weeks.
    Object.defineProperty(document, "visibilityState", { configurable: true, get: () => "visible" });
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      window.dispatchEvent(new Event("pointerdown"));
      render(<App />);
      await screen.findByRole("button", { name: i18n.t("today.proxy.start") });
      expect(document.documentElement.dataset.performance).toBe("normal");
      const reads = () => apiMocks.getOverview.mock.calls.length + apiMocks.getDesktopBridgeStatus.mock.calls.length;

      await vi.advanceTimersByTimeAsync(IDLE_AFTER_MS);
      expect(document.documentElement.dataset.performance).toBe("idle");
      const idleReads = reads();
      const idleOverviews = apiMocks.getOverview.mock.calls.length;
      await vi.advanceTimersByTimeAsync(60 * 60_000);
      expect(reads()).toBe(idleReads);

      window.dispatchEvent(new Event("pointermove"));
      expect(document.documentElement.dataset.performance).toBe("normal");
      await waitFor(() => expect(apiMocks.getOverview.mock.calls.length).toBe(idleOverviews + 1));
    } finally {
      vi.useRealTimers();
    }
  });
});
