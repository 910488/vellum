/**
 * 帳號切換的預覽台（開發用，不進打包產物）。
 *
 * 要看的是切換後的樣子與各種「現在切不動」的原因：額度用完、需重新授權、
 * 路由沒開、Claude 沒接上。真機上要湊齊這些得等好幾天。
 *
 *   pnpm dev:renderer   然後開 /preview/accounts.html
 */
import { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { AccountSwitcher } from "@/components/AccountSwitcher";
import { usePreviewCaptureReady } from "@/dev/usePreviewCaptureReady";
import { getLocalePreference, setLocalePreference } from "@/i18n";
import { APP_LOCALES, type LocalePreference } from "@/i18n/locale";
import { api } from "@/lib/api";
import { claudeCodeApi, type ClaudeCodeStatus } from "@/lib/claudeCode";
import type { QuotaPoolStatus, QuotaSnapshot } from "@/types";

import "@/styles/tokens.css";
import "@/styles/base.css";
import "@/styles/components.css";

const SCENES = {
  manual: "手動切換",
  pool: "自動輪替中",
  poolEmpty: "輪替開著但沒有人加入",
  single: "只有一個帳號",
  none: "沒有帳號、Claude 沒接上",
  routingOff: "路由沒開",
  fails: "切換失敗",
} as const;
type Scene = keyof typeof SCENES;

const hours = (value: number) => new Date(Date.now() + value * 3_600_000).toISOString();
const quota = (unit: "hour" | "week", used: number, reset: number): QuotaSnapshot => ({
  routeId: "openai-official", usedPercent: used, period: { unit, amount: unit === "hour" ? 5 : null },
  resetAt: hours(reset), tier: null, stale: false,
});

const OPENAI = [
  { accountId: "acct_a", email: "joe84@example.com", planType: "Plus", windows: [quota("hour", 38, 1.6), quota("week", 59, 56)] },
  { accountId: "acct_b", email: "joe.work.with.a.rather.long.address@lumenworks.example", planType: "Business", windows: [quota("hour", 100, 2.2), quota("week", 22, 90)] },
  { accountId: "acct_c", email: "joe.demo@lumenworks.example", planType: "Business", windows: [quota("week", 93, 30)] },
];

let scene: Scene = "manual";
let chosen = "acct_a";
let pool: QuotaPoolStatus;
let claudeChosen: string | null = "claude-b";

function reset(next: Scene) {
  scene = next;
  chosen = "acct_a";
  claudeChosen = next === "none" ? null : "claude-b";
  pool = {
    enabled: next === "pool" || next === "poolEmpty", strategy: "balanced",
    members: OPENAI.map(({ accountId }) => ({
      accountId, inPool: next === "pool" && accountId !== "acct_c", paused: false, weeklyFloor: 20, maintainFiveHourWindow: false,
    })),
    activeAccountId: next === "pool" ? "acct_a" : null,
  };
}
reset("manual");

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

const claudeAccount = (id: string, label: string, five: number, week: number, extra: object = {}) => ({
  id, label, expiresAt: 9999999999, reauthorizeRequired: false, gate: { fiveHour: 10, sevenDay: 10 }, gated: false,
  maintainFiveHour: false, fiveHourError: null,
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
    selected: claudeChosen, loginPending: false, loginError: null, switchedFrom: null,
    accounts: scene === "none" ? [] : [
      claudeAccount("claude-a", "claude.personal@example.com", 95, 27, { gated: true }),
      claudeAccount("claude-b", "claude.work@example.com", 8, 41),
      claudeAccount("claude-c", "claude.old@example.com", 0, 0, { reauthorizeRequired: true, usage: null }),
    ],
  },
} as ClaudeCodeStatus);
claudeCodeApi.select = async (accountId) => {
  if (scene === "fails") { await settle(null); throw new Error("the account must be authorized again"); }
  claudeChosen = accountId;
  return settle(await claudeCodeApi.status());
};

const THEMES = ["light", "dark"] as const;

function Harness() {
  usePreviewCaptureReady();
  const [current, setCurrent] = useState<Scene>("manual");
  const [pref, setPref] = useState<LocalePreference>(getLocalePreference());
  const [theme, setTheme] = useState<(typeof THEMES)[number]>("light");
  useEffect(() => { document.documentElement.dataset.theme = theme; }, [theme]);
  return (
    <>
      <div className="devbar">
        <label>
          <span>場景</span>
          <select value={current} onChange={(event) => {
            const next = event.target.value as Scene;
            reset(next);
            setCurrent(next);
          }}>
            {Object.entries(SCENES).map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </label>
        <label>
          <span>語言</span>
          <select value={pref} onChange={(event) => {
            const next = event.target.value as LocalePreference;
            setPref(next);
            void setLocalePreference(next);
          }}>
            {APP_LOCALES.map((locale) => <option key={locale} value={locale}>{locale}</option>)}
          </select>
        </label>
        <label>
          <span>主題</span>
          <select value={theme} onChange={(event) => setTheme(event.target.value as (typeof THEMES)[number])}>
            {THEMES.map((value) => <option key={value} value={value}>{value}</option>)}
          </select>
        </label>
      </div>
      <div className="shell" style={{ gridTemplateColumns: "minmax(0, 1fr)", gridTemplateRows: "minmax(0, 1fr)" }}>
        <div className="canvas">
          <div className="stack">
            <AccountSwitcher key={current} active proxyRunning={current !== "routingOff"} onManage={() => {}} />
          </div>
        </div>
      </div>
    </>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(<Harness />);
