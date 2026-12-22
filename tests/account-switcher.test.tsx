import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "i18next";
import "@/i18n";
import { AccountSwitcher } from "@/components/AccountSwitcher";
import { api } from "@/lib/api";
import { claudeCodeApi, type ClaudeCodeStatus } from "@/lib/claudeCode";
import type { CodexOAuthStatus, QuotaPoolSettings, QuotaPoolStatus, QuotaSnapshot } from "@/types";

const IDS = ["acct-a", "acct-b", "acct-c"];
let chosen: string;
let pool: QuotaPoolStatus;
let claude: ClaudeCodeStatus;
let calls: string[];

const oauth = (): CodexOAuthStatus => ({
  authenticated: true, defaultAccountId: chosen, selectionRevision: 1, selectionVerified: true, selectedAt: 1,
  accounts: IDS.map((accountId) => ({ accountId, email: `${accountId}@example.com`, authenticatedAt: 1, isDefault: accountId === chosen })),
});
const windows = (fiveHour: number, weekly: number): QuotaSnapshot[] => [
  { routeId: "openai-official", usedPercent: fiveHour, period: { unit: "hour", amount: 5 }, resetAt: null, tier: null, stale: false },
  { routeId: "openai-official", usedPercent: weekly, period: { unit: "week", amount: null }, resetAt: null, tier: null, stale: false },
];

beforeEach(async () => {
  await i18n.changeLanguage("zh-TW");
  chosen = "acct-a";
  calls = [];
  pool = {
    enabled: false, strategy: "balanced", activeAccountId: null,
    members: IDS.map((accountId, index) => ({ accountId, inPool: index < 2, paused: false, weeklyFloor: 30, maintainFiveHourWindow: index === 1 })),
  };
  claude = {
    running: true, projects: [], scope: "user", port: 1, settingsMatch: true, recoveryRequired: false, notice: null,
    trust: { supported: true, sha256: null, trusted: true, managed: true, recoveryRequired: false },
    routing: { activeRequests: 0, desktopRequests: 0, records: [] },
    accounts: { selected: "claude-a", loginPending: false, loginError: null, accounts: [
      { id: "claude-a", label: "Claude A", expiresAt: 1, reauthorizeRequired: false,
        usage: { observedAt: 1, fiveHour: { utilization: 97, resetsAt: "2020-01-01T00:00:00Z" }, sevenDay: { utilization: 41, resetsAt: null } } },
      { id: "claude-b", label: "Claude B", expiresAt: 1, reauthorizeRequired: true },
    ] },
  };
  vi.spyOn(api, "getCodexOAuthStatus").mockImplementation(async () => oauth());
  vi.spyOn(api, "getCodexQuotaPool").mockImplementation(async () => pool);
  vi.spyOn(api, "getCodexOAuthAccountQuota").mockImplementation(async (id) => windows(id === "acct-b" ? 100 : 20, 50));
  vi.spyOn(api, "setDefaultCodexOAuthAccount").mockImplementation(async (id) => { calls.push(`default:${id}`); chosen = id; return oauth(); });
  vi.spyOn(api, "setCodexQuotaPool").mockImplementation(async (next: QuotaPoolSettings) => {
    calls.push(`pool:${next.enabled}`);
    pool = { ...next, activeAccountId: null };
    return pool;
  });
  vi.spyOn(claudeCodeApi, "status").mockImplementation(async () => structuredClone(claude));
  vi.spyOn(claudeCodeApi, "usage").mockImplementation(async () => structuredClone(claude));
  vi.spyOn(claudeCodeApi, "setGate").mockImplementation(async (id, gate) => {
    claude.accounts.accounts.find((account) => account.id === id)!.gate = gate;
    return structuredClone(claude);
  });
  vi.spyOn(claudeCodeApi, "select").mockImplementation(async (id) => { claude.accounts.selected = id; return structuredClone(claude); });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const row = (name: string) => screen.findByRole("radio", { name: new RegExp(name) });
const gate = (label: string) => screen.findByRole("slider", { name: label }) as Promise<HTMLInputElement>;
const drag = (slider: HTMLInputElement, floor: number) => {
  fireEvent.change(slider, { target: { value: String(floor) } });
  fireEvent.pointerUp(slider);
};
const show = (props: Partial<Parameters<typeof AccountSwitcher>[0]> = {}) =>
  render(<AccountSwitcher active proxyRunning onManage={() => {}} {...props} />);

describe("account switcher", () => {
  it("switches ChatGPT from the row and says which one is in use", async () => {
    show();
    expect((await row("acct-a")).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(await row("acct-c"));
    await waitFor(async () => expect((await row("acct-c")).getAttribute("aria-checked")).toBe("true"));
    expect(calls).toEqual(["default:acct-c"]);
    expect((await row("acct-a")).getAttribute("aria-checked")).toBe("false");
  });

  it("keeps the old account when the switch is refused", async () => {
    vi.mocked(api.setDefaultCodexOAuthAccount).mockRejectedValue("sign-in expired");
    show();
    fireEvent.click(await row("acct-b"));
    await screen.findByText(i18n.t("accounts.failed", { detail: "sign-in expired" }));
    expect((await row("acct-a")).getAttribute("aria-checked")).toBe("true");
  });

  it("does not call a switch done when the backend did not verify it", async () => {
    vi.mocked(api.setDefaultCodexOAuthAccount).mockImplementation(async () => ({ ...oauth(), selectionVerified: false }));
    show();
    fireEvent.click(await row("acct-b"));
    await screen.findByText(new RegExp(i18n.t("accounts.unverified")));
  });

  it("leaves rotation only after the chosen account was accepted", async () => {
    pool = { ...pool, enabled: true, activeAccountId: "acct-b" };
    show();
    expect((await row("acct-b")).getAttribute("aria-checked")).toBe("true");
    await screen.findByText(i18n.t("accounts.autoHint"));
    const members = pool.members;
    fireEvent.click(await row("acct-a"));
    await waitFor(() => expect(calls).toEqual(["default:acct-a", "pool:false"]));
    // Gates, order and the five-hour setting are the user's; leaving keeps them.
    expect(pool.members).toEqual(members);
    expect(pool.strategy).toBe("balanced");

    cleanup();
    calls = [];
    pool = { ...pool, enabled: true, activeAccountId: "acct-b" };
    vi.mocked(api.setDefaultCodexOAuthAccount).mockRejectedValue("sign-in expired");
    show();
    fireEvent.click(await row("acct-c"));
    await screen.findByText(i18n.t("accounts.failed", { detail: "sign-in expired" }));
    expect(calls).toEqual([]);
    expect(pool.enabled).toBe(true);
  });

  it("says why a rotating account is being skipped", async () => {
    pool = { ...pool, enabled: true, activeAccountId: "acct-a" };
    show();
    await within(await row("acct-b")).findByText(i18n.t("models.ui.pool.reason.fiveHour"));
    within(await row("acct-c")).getByText(i18n.t("models.ui.pool.outside"));
  });

  it("switches Claude back to the original account and locks one that must sign in again", async () => {
    show();
    // Its window reset long ago, so the old 97% used is no longer true.
    within((await row("Claude A")).closest("li")!).getByText("100%");
    expect(((await row("Claude B")) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(await row(i18n.t("claudeCode.original").slice(0, 3)));
    await waitFor(() => expect(claudeCodeApi.select).toHaveBeenCalledWith(null));
  });

  it("sets a ChatGPT gate on the weekly bar without switching accounts", async () => {
    show();
    const slider = await gate(i18n.t("models.ui.pool.gateLabel", { account: "acct-b@example.com" }));
    expect(slider.value).toBe("30");
    // Changed on the Models page since this card last read it.
    pool = { ...pool, members: pool.members.map((member) => member.accountId === "acct-c" ? { ...member, weeklyFloor: 55 } : member) };
    const before = pool.members;
    drag(slider, 45);
    expect(slider.value).toBe("45");
    await waitFor(() => expect(api.setCodexQuotaPool).toHaveBeenCalledOnce());
    expect(pool.members).toEqual(before.map((member) => member.accountId === "acct-b" ? { ...member, weeklyFloor: 45 } : member));
    expect(calls).toEqual(["pool:false"]);
    await screen.findByText(i18n.t("accounts.gateNeedsPool"));
    expect(slider.value).toBe("45");
  });

  it("offers a gate only where the pool would follow it", async () => {
    pool = { ...pool, enabled: true, activeAccountId: "acct-a" };
    show();
    await gate(i18n.t("models.ui.pool.gateLabel", { account: "acct-a@example.com" }));
    expect(screen.queryByRole("slider", { name: i18n.t("models.ui.pool.gateLabel", { account: "acct-c@example.com" }) })).toBeNull();
    expect(screen.queryByText(i18n.t("accounts.gateNeedsPool"))).toBeNull();
  });

  it("changes one Claude gate and leaves the other window alone", async () => {
    claude.accounts.accounts[0]!.gate = { fiveHour: 15, sevenDay: 5 };
    show();
    const label = (window: "fiveHour" | "sevenDay") =>
      i18n.t("claudeCode.gateLabel", { account: "Claude A", window: i18n.t(`claudeCode.${window}Name`) });
    drag(await gate(label("sevenDay")), 25);
    drag(await gate(label("fiveHour")), 40);
    await waitFor(() => expect(vi.mocked(claudeCodeApi.setGate).mock.calls).toEqual([
      ["claude-a", { fiveHour: 15, sevenDay: 25 }],
      ["claude-a", { fiveHour: 40, sevenDay: 25 }],
    ]));
    expect(claudeCodeApi.select).not.toHaveBeenCalled();
  });

  it("puts a gate back and says why when it could not be saved", async () => {
    vi.mocked(api.setCodexQuotaPool).mockRejectedValue("disk full");
    show();
    const slider = await gate(i18n.t("models.ui.pool.gateLabel", { account: "acct-b@example.com" }));
    drag(slider, 45);
    await screen.findByText(i18n.t("accounts.gateFailed", { detail: "disk full" }));
    await waitFor(() => expect(slider.value).toBe("30"));
  });

  it("reads Claude usage only when the page is refreshed", async () => {
    const onRefreshed = vi.fn();
    const view = show({ onRefreshed });
    await row("Claude A");
    expect(claudeCodeApi.usage).not.toHaveBeenCalled();
    view.rerender(<AccountSwitcher active proxyRunning onManage={() => {}} onRefreshed={onRefreshed} refreshVersion={1} />);
    await waitFor(() => expect(onRefreshed).toHaveBeenCalledOnce());
    expect(vi.mocked(claudeCodeApi.usage).mock.calls).toEqual([["claude-a"]]);
    expect(api.getCodexOAuthAccountQuota).toHaveBeenCalledWith("acct-a", true);
  });

  it("says when a choice has no effect yet", async () => {
    claude.running = false;
    show({ proxyRunning: false });
    await screen.findByText(i18n.t("accounts.routingOff"));
    await screen.findByText(i18n.t("accounts.claudeOff"));
  });
});
