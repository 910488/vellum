/**
 * 整個 app 的預覽台（開發用，不進打包產物）。
 *
 * 跟真的一樣的外框與分頁，資料是假的：Proxy 開著、兩邊各有幾個帳號，
 * 點了會真的切過去。
 *
 *   pnpm dev:renderer   然後開 /preview/app.html
 */
import ReactDOM from "react-dom/client";
import { App } from "@/App";
import "@/dev/sampleAccounts";
import "@/i18n";
import { api } from "@/lib/api";
import { applyThemePreference, readThemePreference } from "@/lib/theme";

import "@/styles/tokens.css";
import "@/styles/base.css";
import "@/styles/components.css";

const { getOverview, startProxy, stopProxyAndRestore } = api;
api.getOverview = async (force) => ({
  ...await getOverview(force),
  lastSuccessfulRoute: { routeId: "openai", provider: "OpenAI", model: "gpt-5.6-sol", createdAt: Math.floor(Date.now() / 1000) - 60 },
});
/* 一年份的用量，比例照真的：九成以上是快取。一個月前還沒記快取。 */
api.getUsageActivity = async () => {
  const days = Array.from({ length: 365 }, (_, index) => {
    const date = new Date();
    date.setDate(date.getDate() - (364 - index));
    const busy = index === 364 ? 1.9 : date.getDay() % 6 ? 0.4 + ((index * 7919) % 100) / 90 : 0.1;
    const outputTokens = Math.round(6_000_000 * busy);
    const fresh = Math.round(1_900_000 * busy);
    const cached = Math.round(318_000_000 * busy);
    return {
      date: [date.getFullYear(), date.getMonth() + 1, date.getDate()]
        .map((part) => String(part).padStart(2, "0"))
        .join("-"),
      tokens: outputTokens + fresh + cached,
      outputTokens,
      cacheTokens: index < 335 ? null : cached,
      profileTokens: 0,
      requests: Math.round(2_800 * busy),
    };
  });
  const totalTokens = days.reduce((sum, day) => sum + day.tokens, 0);
  return {
    days,
    totalTokens,
    peakTokens: Math.max(...days.map((day) => day.tokens)),
    longestTaskDurationMs: 4_920_000,
    currentStreakDays: 41,
    longestStreakDays: 92,
    providers: [
      { routeId: "claude-code", provider: "Claude Code", tokens: Math.round(totalTokens * 0.8), accountCount: 0, source: "proxy" as const },
      { routeId: "openai", provider: "OpenAI", tokens: Math.round(totalTokens * 0.17), accountCount: 3, source: "codex_profile" as const },
      { routeId: "local", provider: "Local Qwen4", tokens: Math.round(totalTokens * 0.03), accountCount: 0, source: "proxy" as const },
    ],
    officialSource: "codex_profile" as const,
    warning: null,
  };
};
let proxy = await startProxy();
api.getProxyStatus = async () => proxy;
api.startProxy = async () => (proxy = await startProxy());
api.stopProxyAndRestore = async () => (proxy = await stopProxyAndRestore());

applyThemePreference(readThemePreference());
ReactDOM.createRoot(document.getElementById("root")!).render(<App />);
