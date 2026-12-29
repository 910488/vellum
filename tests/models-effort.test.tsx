import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import i18n from "i18next";
import { Models } from "@/screens/Models";
import type { ModelCapability, ModelRoute, Route, RouteReprobeReport } from "@/types";

// Covers the OpenCode Zen Effort re-probe fix: an unprobed/inconclusive
// Effort result must never render as "Automatic" (indistinguishable from a
// provider that genuinely has no discrete levels), and a Provider-level
// re-probe must report a real succeeded/failed summary instead of a bare
// pass/fail.

const apiMocks = vi.hoisted(() => ({
  listRoutes: vi.fn(),
  listModelRoutes: vi.fn(),
  getCatalogStatus: vi.fn(),
  getCodexOAuthStatus: vi.fn(),
  getCodexQuotaPool: vi.fn(),
  setCodexQuotaPool: vi.fn(),
  getChatFallbackSettings: vi.fn(),
  getCodexOAuthAccountQuota: vi.fn(),
  getCodexOAuthResetCredits: vi.fn(),
  getGrokAccountStatus: vi.fn(),
  reprobeRouteCapabilities: vi.fn(),
  reprobeRouteModelCapability: vi.fn(),
}));

vi.mock("@/lib/api", () => ({ api: apiMocks }));

const zenRoute: Route = {
  id: "zen-route",
  name: "OpenCode Zen",
  baseUrl: "https://opencode.ai/zen/v1",
  model: "not-probed-model",
  wire: "chat",
  isCurrent: false,
  serverSideResume: false,
  streaming: true,
  reasoning: true,
  providerKind: "openAiCompatible",
  authKind: "bearer",
  enabled: true,
  models: ["not-probed-model", "indeterminate-model", "auto-model", "supported-model"],
  selectedModels: [
    "not-probed-model",
    "indeterminate-model",
    "auto-model",
    "supported-model",
  ],
  contextWindow: 128_000,
  modelCapabilities: [
    {
      model: "not-probed-model",
      contextWindow: 128_000,
      wire: "chat",
      streaming: true,
      reasoning: true,
      toolCalling: true,
      probeVersion: 4,
      reasoningEfforts: [],
      effortProbeStatus: "not_probed",
    } as ModelCapability,
    {
      model: "indeterminate-model",
      contextWindow: 128_000,
      wire: "chat",
      streaming: true,
      reasoning: true,
      toolCalling: true,
      probeVersion: 4,
      reasoningEfforts: [],
      effortProbeStatus: "indeterminate",
      effortProbeIssue: "provider_ignores_unknown_effort",
      probeAttempts: [{
        stage: "effort",
        wire: "chat",
        outcome: "provider_ignores_unknown_effort",
        durationMs: 1_500,
        timeout: false,
        message: "provider accepted the invalid negative control",
      }],
    } as ModelCapability,
    {
      model: "auto-model",
      contextWindow: 128_000,
      wire: "chat",
      streaming: true,
      reasoning: true,
      toolCalling: true,
      probeVersion: 4,
      reasoningEfforts: [],
      effortProbeStatus: "not_applicable",
      effortProbeVersion: 1,
    } as ModelCapability,
    {
      model: "supported-model",
      contextWindow: 128_000,
      wire: "chat",
      streaming: true,
      reasoning: true,
      toolCalling: true,
      probeVersion: 4,
      reasoningEfforts: ["low", "high"],
      effortProbeStatus: "supported",
      effortProbeVersion: 1,
    } as ModelCapability,
  ],
};

const zenModelRoutes: ModelRoute[] = zenRoute.models.map((model) => ({
  catalogId: `${zenRoute.id}:${model}`,
  displayName: `[OpenCode Zen] ${model}`,
  routeId: zenRoute.id,
  upstreamModel: model,
  contextWindow: 128_000,
  wire: "chat",
  reasoning: true,
  streaming: true,
  reasoningEfforts: [],
  defaultReasoningEffort: null,
  reasoningEffortTransport: "none",
}));

function t(key: string, options?: Record<string, unknown>): string {
  return i18n.t(key, options);
}

function renderModels() {
  return render(
    <Models onChanged={() => {}} refreshVersion={0} onRefreshComplete={() => {}} />,
  );
}

async function openZenTray() {
  // "OpenCode Zen" also appears as the static Add-Provider card's own
  // heading; only the one inside `.prov__name` is this route's Tray label.
  const label = await waitFor(() => {
    const match = document.querySelector(".prov__name");
    if (!match || match.textContent !== "OpenCode Zen") {
      throw new Error("Tray label not rendered yet");
    }
    return match;
  });
  const summary = label.closest("summary")!;
  fireEvent.click(summary);
}

describe("Models screen Effort probe status", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("en");
  });

  beforeEach(() => {
    apiMocks.listRoutes.mockResolvedValue([zenRoute]);
    apiMocks.listModelRoutes.mockResolvedValue(zenModelRoutes);
    apiMocks.getCatalogStatus.mockResolvedValue({ proxyRunning: false, injectedModelIds: [] });
    apiMocks.getCodexOAuthStatus.mockResolvedValue({
      authenticated: false,
      defaultAccountId: null,
      accounts: [],
    });
    apiMocks.getCodexQuotaPool.mockResolvedValue({
      enabled: false,
      strategy: "rank",
      members: [],
      activeAccountId: null,
    });
    apiMocks.getChatFallbackSettings.mockResolvedValue({ enabled: false });
    apiMocks.getGrokAccountStatus.mockResolvedValue({
      authenticated: false,
      defaultAccountId: null,
      accounts: [],
    });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it("picks up an account switched elsewhere when the page is shown again", async () => {
    const status = (selected: string) => ({ authenticated: true, defaultAccountId: selected, accounts: ["a", "b"].map(
      (accountId) => ({ accountId, email: `${accountId}@example.test`, authenticatedAt: 1, isDefault: accountId === selected }),
    ) });
    apiMocks.getCodexOAuthStatus.mockResolvedValue(status("a"));
    apiMocks.getCodexOAuthAccountQuota.mockResolvedValue([]);
    apiMocks.getCodexOAuthResetCredits.mockResolvedValue({ credits: [], availableCount: 0 });
    const page = (active: boolean) =>
      <Models active={active} refreshVersion={0} onRefreshComplete={vi.fn()} onChanged={vi.fn()} />;
    const { rerender } = render(page(true));
    await waitFor(() => expect(apiMocks.getCodexOAuthAccountQuota).toHaveBeenCalledTimes(2));

    // Coming back with nothing changed must not spend another quota lookup.
    rerender(page(false));
    const reads = apiMocks.getCodexOAuthStatus.mock.calls.length;
    rerender(page(true));
    await waitFor(() => expect(apiMocks.getCodexOAuthStatus).toHaveBeenCalledTimes(reads + 1));
    await act(async () => {});
    expect(apiMocks.getCodexOAuthAccountQuota).toHaveBeenCalledTimes(2);

    rerender(page(false));
    apiMocks.getCodexOAuthStatus.mockResolvedValue(status("b"));
    rerender(page(true));
    await waitFor(() => expect(apiMocks.getCodexOAuthAccountQuota).toHaveBeenCalledTimes(4));
  });

  it("saves a gate only on commit and allows reordering a paused pool member", async () => {
    apiMocks.getCodexOAuthStatus.mockResolvedValue({ authenticated: true, defaultAccountId: "a", accounts: [
      { accountId: "a", email: "a@example.test", authenticatedAt: 1, isDefault: true },
      { accountId: "b", email: "b@example.test", authenticatedAt: 1, isDefault: false },
    ] });
    apiMocks.getCodexQuotaPool.mockResolvedValue({ enabled: true, strategy: "rank", activeAccountId: null, members: [
      { accountId: "a", inPool: true, paused: false, weeklyFloor: 20 },
      { accountId: "b", inPool: true, paused: true, weeklyFloor: 0 },
    ] });
    apiMocks.getCodexOAuthAccountQuota.mockResolvedValue([
      { usedPercent: 10, period: { unit: "hour", amount: 5 }, resetAt: null },
      { usedPercent: 10, period: { unit: "week", amount: null }, resetAt: null },
    ]);
    apiMocks.getCodexOAuthResetCredits.mockResolvedValue({ credits: [], availableCount: 0 });
    apiMocks.setCodexQuotaPool.mockImplementation(async (settings) => ({ ...settings, activeAccountId: null }));
    renderModels();
    const slider = (await screen.findAllByRole("slider"))[0]!;
    // Secondary account actions stay available without crowding the row.
    const menu = screen.getAllByLabelText(t("tabPolish.moreActions"))[0]!.closest("details")!;
    expect(menu.open).toBe(false);
    expect(within(menu).getByRole("button", { name: t("models.ui.pool.pause"), hidden: true })).toBeTruthy();
    fireEvent.change(slider, { target: { value: "35" } });
    expect(apiMocks.setCodexQuotaPool).not.toHaveBeenCalled();
    fireEvent.pointerUp(slider);
    fireEvent.blur(slider);
    await waitFor(() => expect(apiMocks.setCodexQuotaPool).toHaveBeenCalledTimes(1));
    expect(apiMocks.setCodexQuotaPool.mock.calls[0]![0].members[0].weeklyFloor).toBe(35);
    const up = screen.getAllByRole("button", { name: t("models.ui.pool.moveUp") })[1]!;
    await waitFor(() => expect((up as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(up);
    await waitFor(() => expect(apiMocks.setCodexQuotaPool).toHaveBeenCalledTimes(2));
    expect(apiMocks.setCodexQuotaPool.mock.calls[1]![0].members[0].accountId).toBe("b");
  });

  it("saves smart balance and reports the backend selection instead of first priority", async () => {
    apiMocks.getCodexOAuthStatus.mockResolvedValue({ authenticated: true, defaultAccountId: "a", accounts: [
      { accountId: "a", email: "a@example.test", authenticatedAt: 1, isDefault: true },
      { accountId: "b", email: "b@example.test", authenticatedAt: 1, isDefault: false },
    ] });
    apiMocks.getCodexQuotaPool.mockResolvedValue({ enabled: true, strategy: "rank", activeAccountId: "b", members: [
      { accountId: "a", inPool: true, paused: false, weeklyFloor: 0 },
      { accountId: "b", inPool: true, paused: false, weeklyFloor: 0 },
    ] });
    apiMocks.getCodexOAuthAccountQuota.mockResolvedValue([
      { usedPercent: 10, period: { unit: "week", amount: null }, resetAt: null },
    ]);
    apiMocks.getCodexOAuthResetCredits.mockResolvedValue({ credits: [], availableCount: 0 });
    apiMocks.setCodexQuotaPool.mockImplementation(async (settings) => ({ ...settings, activeAccountId: "b" }));
    renderModels();
    const strategy = await screen.findByRole("combobox", { name: t("models.ui.pool.strategyLabel") });
    await screen.findByText(t("models.ui.pool.lastSelected", { account: "b@example.test · Workspace b" }));
    const activeRank = document.querySelector(".acct__rank--active");
    expect(activeRank?.textContent).toContain("b@example.test");
    expect(activeRank?.querySelector("b")?.textContent).toBe("2");
    fireEvent.change(strategy, { target: { value: "balanced" } });
    await waitFor(() => expect(apiMocks.setCodexQuotaPool).toHaveBeenCalledTimes(1));
    expect(apiMocks.setCodexQuotaPool.mock.calls[0]![0].strategy).toBe("balanced");
    await screen.findByText(t("models.ui.pool.balancedHint"));
    expect((strategy as HTMLSelectElement).value).toBe("balanced");
  });

  it("shows a weekly-only pool account as usable without a five-hour automation control", async () => {
    apiMocks.getCodexOAuthStatus.mockResolvedValue({ authenticated: true, defaultAccountId: "pro", accounts: [
      { accountId: "pro", email: "pro@example.test", planType: "pro", authenticatedAt: 1, isDefault: true },
    ] });
    apiMocks.getCodexQuotaPool.mockResolvedValue({ enabled: true, strategy: "rank", activeAccountId: "pro", members: [
      { accountId: "pro", inPool: true, paused: false, weeklyFloor: 0, maintainFiveHourWindow: true },
    ] });
    apiMocks.getCodexOAuthAccountQuota.mockResolvedValue([
      { usedPercent: 0, period: { unit: "week", amount: null }, resetAt: null },
    ]);
    apiMocks.getCodexOAuthResetCredits.mockResolvedValue({ credits: [], availableCount: 0 });
    renderModels();
    await screen.findByRole("slider");
    expect(screen.queryByText(t("models.ui.pool.reason.missingQuota"))).toBeNull();
    expect(screen.queryByTitle(t("quotaActions.fiveHourHint"))).toBeNull();
    expect(screen.getAllByRole("progressbar").some((meter) => meter.getAttribute("aria-valuenow") === "100")).toBe(true);
  });

  // The Effort label lives alongside sibling text nodes inside one
  // `.menu__caps` span (not its own wrapped element), so `getByText`'s exact
  // whole-element matching cannot find it directly — check the row's
  // rendered text content instead.
  async function effortCapsText(model: string): Promise<string> {
    const row = (await screen.findByText(model)).closest(".menu__row")!;
    return row.querySelector(".menu__caps")?.textContent ?? "";
  }

  it("never renders a never-probed model's Effort as Automatic", async () => {
    renderModels();
    await openZenTray();

    const caps = await effortCapsText("not-probed-model");
    expect(caps).toContain(t("models.ui.modelCatalog.effortNotProbed"));
    expect(caps).not.toContain(t("models.ui.modelCatalog.auto"));
  });

  it("renders an inconclusive probe distinctly from both Automatic and never-probed", async () => {
    renderModels();
    await openZenTray();

    const caps = await effortCapsText("indeterminate-model");
    expect(caps).toContain(t("models.ui.modelCatalog.effortUnverified"));
    expect(caps).not.toContain(t("models.ui.modelCatalog.auto"));
    expect(caps).not.toContain(t("models.ui.modelCatalog.effortNotProbed"));
    const row = (await screen.findByText("indeterminate-model")).closest(".menu__row")!;
    expect(row.textContent).toContain(t("models.ui.modelCatalog.effortReasonIgnored"));
  });

  it("only renders Automatic once the probe genuinely confirmed no discrete levels", async () => {
    renderModels();
    await openZenTray();

    const caps = await effortCapsText("auto-model");
    expect(caps).toContain(t("models.ui.modelCatalog.auto"));
  });

  it("shows the verified levels for a model with a determined Supported outcome", async () => {
    renderModels();
    await openZenTray();

    const caps = await effortCapsText("supported-model");
    expect(caps).toContain("low / high");
  });

  it("offers retry only when another probe can produce new evidence", async () => {
    renderModels();
    await openZenTray();

    const neverProbed = (await screen.findByText("not-probed-model")).closest(
      ".menu__row",
    ) as HTMLElement;
    expect(
      within(neverProbed).getByRole("button", { name: t("models.ui.probe.verifyModel") }),
    ).toBeTruthy();
    // The Provider accepted the invalid negative-control value. Repeating the
    // same probe cannot establish support, so the UI explains the result and
    // does not offer a misleading retry loop.
    const indeterminate = (await screen.findByText("indeterminate-model")).closest(
      ".menu__row",
    ) as HTMLElement;
    expect(
      within(indeterminate).queryByRole("button", {
        name: t("models.ui.modelCatalog.retryEffortProbe"),
      }),
    ).toBeNull();
    // "auto-model" and "supported-model" have a determined Effort outcome
    // and a verified harness, so no retry affordance is needed.
    for (const model of ["auto-model", "supported-model"]) {
      const row = (await screen.findByText(model)).closest(".menu__row") as HTMLElement;
      expect(
        within(row).queryByRole("button", { name: t("models.ui.probe.verifyModel") }),
      ).toBeNull();
    }
  });

  it("shows the targeted-selection count while a Provider re-probe is running, then a real summary", async () => {
    let resolveReprobe: (report: RouteReprobeReport) => void = () => {};
    apiMocks.reprobeRouteCapabilities.mockImplementation(
      () =>
        new Promise<RouteReprobeReport>((resolve) => {
          resolveReprobe = resolve;
        }),
    );
    renderModels();
    await openZenTray();

    const reprobeButton = screen.getByRole("button", { name: t("models.ui.modelCatalog.reprobe") });
    const hint = reprobeButton.closest(".menu__foot")!.querySelector(".rows__hint")!;
    fireEvent.click(reprobeButton);

    await waitFor(() =>
      expect(hint.textContent).toContain(
        t("models.ui.modelCatalog.reprobeInProgress", { count: zenRoute.selectedModels!.length }),
      ),
    );

    act(() =>
      resolveReprobe({
        discovered: 4,
        targeted: 4,
        succeeded: 3,
        failed: 1,
        skipped: 0,
        errors: [{
          model: "indeterminate-model",
          message: "quota exhausted",
          stage: "typedTool",
          outcome: "provider_quota",
          status: 429,
          timeout: false,
          retryAfter: 45,
        }],
      }),
    );

    await waitFor(() =>
      expect(hint.textContent).toContain(
        t("models.ui.modelCatalog.reprobeSummaryWithFailures", {
          succeeded: 3,
          targeted: 4,
          failed: 1,
        }),
      ),
    );
    expect(
      screen.getByText(
        "indeterminate-model · typedTool · HTTP 429 · Retry-After 45s: quota exhausted",
      ),
    ).toBeTruthy();
  });
});
