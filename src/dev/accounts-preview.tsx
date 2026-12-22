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
import { resetAccounts, SCENES, type Scene } from "@/dev/sampleAccounts";
import { usePreviewCaptureReady } from "@/dev/usePreviewCaptureReady";
import { getLocalePreference, setLocalePreference } from "@/i18n";
import { APP_LOCALES, type LocalePreference } from "@/i18n/locale";

import "@/styles/tokens.css";
import "@/styles/base.css";
import "@/styles/components.css";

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
            resetAccounts(next);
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
