/**
 * 預覽台共用的帳號資料（開發用，不進打包產物）。
 *
 * 換掉 `api` 與 `claudeCodeApi` 的帳號方法，切換真的會留住，
 * 才看得出切換前後的畫面。
 */
import { api } from "@/lib/api";
import { claudeCodeApi, type ClaudeCodeGate, type ClaudeCodeStatus } from "@/lib/claudeCode";
import type { QuotaPoolStatus, QuotaSnapshot } from "@/types";

export const SCENES = {
  manual: "手動切換",
  pool: "額度池開著",
  poolEmpty: "額度池開著但沒有人加入",
  single: "只有一個帳號",
  none: "沒有帳號、Claude 沒接上",
  routingOff: "路由沒開",
  fails: "切換失敗",
} as const;
export type Scene = keyof typeof SCENES;

const hours = (value: number) => new Date(Date.now() + value * 3_600_000).toISOString();
const quota = (unit: "hour" | "week", used: number, reset: number): QuotaSnapshot => ({
  routeId: "openai-official", usedPercent: used, period: { unit, amount: unit === "hour" ? 5 : null },
  resetAt: hours(reset), tier: null, stale: false,
});

const OPENAI = [
  { accountId: "acct_a", email: "personal@example.com", planType: "Plus", windows: [quota("hour", 38, 1.6), quota("week", 59, 56)] },
  { accountId: "acct_b", email: "someone.with.a.rather.long.address@example.com", planType: "Business", windows: [quota("hour", 100, 2.2), quota("week", 22, 90)] },
  { accountId: "acct_c", email: "shared.demo@example.com", planType: "Business", windows: [quota("week", 93, 30)] },
];

let scene: Scene = "manual";
let chosen = "acct_a";
let pool: QuotaPoolStatus;
let claudeChosen: string | null = "claude-b";
/** What was changed on each Claude account; the usage below is fixed. */
let claudeSet: Record<string, { gate: ClaudeCodeGate; maintainFiveHour: boolean }> = {};
let fableForOpus = false;
let chatFallback = { enabled: false };

export function resetAccounts(next: Scene) {
  scene = next;
  chosen = "acct_a";
  claudeChosen = next === "none" ? null : "claude-b";
  claudeSet = {};
  fableForOpus = false;
  pool = {
    enabled: next === "pool" || next === "poolEmpty", strategy: "balanced",
    members: OPENAI.map(({ accountId }) => ({
      accountId, inPool: next === "pool" && accountId !== "acct_c", paused: false, weeklyFloor: 20, maintainFiveHourWindow: false,
    })),
    activeAccountId: next === "pool" ? "acct_a" : null,
  };
}
resetAccounts("manual");

const settle = <T,>(value: T) => new Promise<T>((resolve) => setTimeout(() => resolve(value), 450));
const accounts = () => scene === "none" ? [] : scene === "single" ? OPENAI.slice(0, 1) : OPENAI;

api.getCodexOAuthStatus = async () => ({
  authenticated: accounts().length > 0, defaultAccountId: accounts().length ? chosen : null,
  selectionRevision: 3, selectionVerified: true, selectedAt: 1,
  accounts: accounts().map(({ accountId, email, planType }) => ({
    accountId, email, planType, authenticatedAt: 1, isDefault: accountId === chosen,
  })),
});
api.getCodexQuotaPool = async () => pool;
api.setCodexQuotaPool = async (next) => settle(pool = { ...next, activeAccountId: next.enabled ? chosen : null });
api.getChatFallbackSettings = async () => chatFallback;
api.setChatFallbackSettings = async (next) => settle(chatFallback = next);
api.setDefaultCodexOAuthAccount = async (accountId) => {
  if (scene === "fails") { await settle(null); throw new Error("the account's sign-in has expired"); }
  chosen = accountId;
  return settle(await api.getCodexOAuthStatus());
};
api.getCodexOAuthAccountQuota = async (accountId) => {
  const account = OPENAI.find((entry) => entry.accountId === accountId);
  if (!account) throw new Error("unknown account");
  return account.windows;
};

const claudeSettings = (id: string) =>
  claudeSet[id] ??= { gate: { fiveHour: 10, sevenDay: 10 }, maintainFiveHour: false };
const claudeAccount = (id: string, label: string, five: number, week: number, extra: object = {}) => ({
  id, label, expiresAt: 9999999999, reauthorizeRequired: false, ...claudeSettings(id),
  gated: 100 - five <= claudeSettings(id).gate.fiveHour || 100 - week <= claudeSettings(id).gate.sevenDay,
  fiveHourError: null,
  usage: {
    observedAt: 1, fiveHour: { utilization: five, resetsAt: hours(3) }, sevenDay: { utilization: week, resetsAt: hours(70) },
    fable: null, creditsEnabled: false,
  },
  ...extra,
});
claudeCodeApi.status = async () => ({
  running: scene !== "none", scope: scene === "none" ? null : "user", projects: [], port: 52039, settingsMatch: true,
  recoveryRequired: false, notice: null,
  trust: { supported: true, sha256: null, trusted: true, managed: true, recoveryRequired: false },
  routing: { activeRequests: 0, desktopRequests: 0, lastError: null, records: [] },
  accounts: {
    selected: claudeChosen, fableForOpus, loginPending: false, loginError: null, switchedFrom: null,
    accounts: scene === "none" ? [] : [
      claudeAccount("claude-a", "claude.personal@example.com", 95, 27),
      claudeAccount("claude-b", "claude.work@example.com", 8, 41),
      claudeAccount("claude-c", "claude.old@example.com", 0, 0, { reauthorizeRequired: true, gated: false, usage: null }),
    ],
  },
} as ClaudeCodeStatus);
claudeCodeApi.select = async (accountId) => {
  if (scene === "fails") { await settle(null); throw new Error("the account must be authorized again"); }
  claudeChosen = accountId;
  return settle(await claudeCodeApi.status());
};
claudeCodeApi.setGate = async (accountId, gate) => {
  if (scene === "fails") { await settle(null); throw new Error("the settings file is read-only"); }
  claudeSettings(accountId).gate = gate;
  return settle(await claudeCodeApi.status());
};
claudeCodeApi.setFiveHour = async (accountId, enabled) => {
  claudeSettings(accountId).maintainFiveHour = enabled;
  return settle(await claudeCodeApi.status());
};
claudeCodeApi.setFableForOpus = async (enabled) => {
  fableForOpus = enabled;
  return settle(await claudeCodeApi.status());
};
claudeCodeApi.usage = async () => settle(await claudeCodeApi.status());
claudeCodeApi.recentProjects = async () => [
  { path: "C:\\code\\example-app", sessions: 12, lastActivityAt: Math.floor(Date.now() / 1000) - 3600 },
];
