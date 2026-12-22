/**
 * 設定頁的預覽台（開發用，不進打包產物）。
 *
 * 掛的是真的 Settings 元件、真的 i18n 資源與 api.ts 的瀏覽器 mock；場景只換
 * 執行狀態，因為「需要重啟」與「暫停接收」平常要真的弄出來才看得到。
 *
 * 開發用：
 *   pnpm dev:renderer   然後開 /preview/settings.html
 */
import { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { usePreviewCaptureReady } from "@/dev/usePreviewCaptureReady";
import { getLocalePreference, setLocalePreference } from "@/i18n";
import { APP_LOCALES, type LocalePreference } from "@/i18n/locale";
import { api } from "@/lib/api";
import { Settings } from "@/screens/Settings";
import { StatusBar } from "@/components/StatusBar";
import { EMPTY_STATUS } from "@/lib/status";
import type { RuntimeStatus } from "@/types";

import "@/styles/tokens.css";
import "@/styles/base.css";
import "@/styles/components.css";

const SCENES = {
  normal: "一切正常",
  restart: "要重新啟動 Codex",
  bridge: "只有 Codex 內的連線要求重啟",
  draining: "暫停接收請求",
} as const;
type Scene = keyof typeof SCENES;

const THEMES = ["light", "dark"] as const;

function runtimeFor(scene: Scene): RuntimeStatus {
  return {
    proxyRunning: true,
    codexManaged: true,
    activeRequests: scene === "draining" ? 2 : 0,
    draining: scene === "draining",
    restartRequired: scene === "restart",
    restartReasons: scene === "restart" ? [{ code: "proxyStoppedCodexRestartRequired", params: {} }] : [],
    liveApplied: scene === "bridge" ? [{ code: "enhancedBridgeLost", params: {} }] : [],
    activeCatalogVersion: "catalog-20261222-1",
  };
}

function installScene(scene: Scene) {
  api.getRuntimeStatus = () => Promise.resolve(runtimeFor(scene));
  api.listCatalogVersions = () =>
    Promise.resolve([
      { id: "catalog-20261222-1", createdAt: 1_798_000_000, path: "" },
      { id: "catalog-20261220-3", createdAt: 1_797_800_000, path: "" },
    ]);
}

function Harness() {
  usePreviewCaptureReady();
  const [scene, setScene] = useState<Scene>("normal");
  const [pref, setPref] = useState<LocalePreference>(getLocalePreference());
  const [theme, setTheme] = useState<(typeof THEMES)[number]>("light");
  installScene(scene);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  return (
    <>
      <div className="devbar">
        <label>
          <span>場景</span>
          <select value={scene} onChange={(event) => setScene(event.target.value as Scene)}>
            {Object.entries(SCENES).map(([value, label]) => (
              <option key={value} value={value}>{label}</option>
            ))}
          </select>
        </label>
        <label>
          <span>語言</span>
          <select
            value={pref}
            onChange={(event) => {
              const next = event.target.value as LocalePreference;
              setPref(next);
              void setLocalePreference(next);
            }}
          >
            {APP_LOCALES.map((locale) => <option key={locale} value={locale}>{locale}</option>)}
          </select>
        </label>
        <label>
          <span>主題</span>
          <select
            value={theme}
            onChange={(event) => setTheme(event.target.value as (typeof THEMES)[number])}
          >
            {THEMES.map((value) => <option key={value} value={value}>{value}</option>)}
          </select>
        </label>
      </div>
      <StatusBar
        status={{
          ...EMPTY_STATUS,
          runtime: runtimeFor(scene),
          bridge: {
            restartRequired: scene === "bridge",
            serving: scene !== "bridge",
            bridgeState: null,
            bridgePid: null,
            officialChildPid: null,
            officialCodexExecutable: null,
            blockers: [],
          },
        }}
        refreshing={false}
        refreshError={null}
        onRefresh={() => {}}
      />
      <div
        className="shell"
        style={{ gridTemplateColumns: "minmax(0, 1fr)", gridTemplateRows: "minmax(0, 1fr)" }}
      >
        <div className="canvas">
          {/* 換場景時整頁重掛，操作結果才不會殘留到下一個場景。 */}
          <Settings key={scene} onChanged={() => {}} refreshVersion={0} onRefreshComplete={() => {}} />
        </div>
      </div>
    </>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(<Harness />);
