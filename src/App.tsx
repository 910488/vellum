import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, recordInvokeResult } from "@/lib/api";
import { EMPTY_STATUS, attention, type SystemStatus } from "@/lib/status";
import { Rail } from "@/components/Rail";
import { StatusBar } from "@/components/StatusBar";
import { UpdatePanel } from "@/components/UpdateCards";
import { Log } from "@/screens/Log";
import { Models } from "@/screens/Models";
import { Settings } from "@/screens/Settings";
import { Today } from "@/screens/Today";
import { accessibleScreen, SCREENS, type ScreenId } from "@/screens/registry";
import { shouldApplyProxyLifecycle } from "@/lib/proxyLifecycle";
import { isUserPresent, onPresenceChange } from "@/lib/presence";
import type { ProxyStatus } from "@/types";

const MAX_WARM_SCREENS = 3;

/**
 * 系統狀態集中在這裡抓一次，往下傳。
 *
 * 以前現況頁自己抓 proxy 狀態、執行狀態頁自己抓一份、導覽軌收到寫死的
 * 埠號與寫死的紅點數字 —— 同一個事實有四份來源，就會有四種說法。
 */
export function App() {
  const { t } = useTranslation();
  const [screen, setScreen] = useState<ScreenId>("today");
  const [mountedScreens, setMountedScreens] = useState<Set<ScreenId>>(
    () => new Set<ScreenId>(["today"]),
  );
  const [status, setStatus] = useState<SystemStatus>(EMPTY_STATUS);
  const [refreshing, setRefreshing] = useState(false);
  const [updatesOpen, setUpdatesOpen] = useState(false);
  const [refreshError, setRefreshError] = useState<string | null>(null);
  const [refreshVersions, setRefreshVersions] = useState<Partial<Record<ScreenId, number>>>({});
  const refreshSequence = useRef(0);
  const statusLoadGeneration = useRef(0);
  const refreshInFlight = useRef<Promise<void> | null>(null);
  const pageRefreshWaiter = useRef<{ version: number; resolve: () => void } | null>(null);
  const canvas = useRef<HTMLElement | null>(null);
  /* 各頁共用同一個捲動容器，所以要各記各的位置，否則從設定底部切去模型會落在半路。 */
  const scrollTops = useRef(new Map<ScreenId, number>());

  const navigate = useCallback((requested: ScreenId) => {
    const next = accessibleScreen(requested);
    if (next === screen) return;
    const startedAt = performance.now();
    scrollTops.current.set(screen, canvas.current?.scrollTop ?? 0);
    setMountedScreens((current) => {
      const updated = new Set(current);
      // Set insertion order doubles as a tiny LRU. Keeping the current page
      // and two recent pages makes ordinary back-and-forth instant without
      // retaining every large screen DOM for the lifetime of the app.
      updated.delete(next);
      updated.add(next);
      while (updated.size > MAX_WARM_SCREENS) {
        const oldest = updated.values().next().value as ScreenId | undefined;
        if (!oldest) break;
        updated.delete(oldest);
      }
      return updated;
    });
    setScreen(next);
    window.requestAnimationFrame(() => {
      recordInvokeResult(
        `ui:navigate:${next}`,
        true,
        undefined,
        Date.now(),
        performance.now() - startedAt,
      );
    });
  }, [screen]);

  useLayoutEffect(() => {
    if (canvas.current) canvas.current.scrollTop = scrollTops.current.get(screen) ?? 0;
  }, [screen]);

  const refresh = useCallback(async (force = false, manageSpinner = true) => {
    if (!force && refreshInFlight.current) {
      return refreshInFlight.current;
    }
    const statusGeneration = ++statusLoadGeneration.current;
    if (manageSpinner) setRefreshing(true);
    const work = (async () => {
      try {
        /* 每一項到了就先畫：總覽要問上游，現況頁不該為了最慢的那一項空白。 */
        const land = <K extends keyof SystemStatus>(key: K, read: Promise<SystemStatus[K]>) =>
          read.then((value) => {
            if (statusGeneration === statusLoadGeneration.current) {
              setStatus((current) => ({ ...current, [key]: value }));
            }
          });
        const results = await Promise.allSettled([
          land("proxy", api.getProxyStatus()),
          land("runtime", api.getRuntimeStatus()),
          land("bridge", api.getDesktopBridgeStatus()),
          land("overview", api.getOverview(force)),
          land("updates", api.getUpdateStatus()),
        ]);
        const failure = results.find(
          (result): result is PromiseRejectedResult => result.status === "rejected",
        );
        setRefreshError(failure ? t("common.statusUpdateFailed", { detail: String(failure.reason) }) : null);
      } finally {
        if (manageSpinner) setRefreshing(false);
        refreshInFlight.current = null;
      }
    })();
    refreshInFlight.current = work;
    return work;
  }, [t]);

  const manualRefresh = useCallback(async () => {
    const version = ++refreshSequence.current;
    setRefreshing(true);
    const pageRefresh = new Promise<void>((resolve) => {
      pageRefreshWaiter.current = { version, resolve };
    });
    setRefreshVersions((current) => ({ ...current, [screen]: version }));
    try {
      await Promise.all([
        refresh(true, false),
        Promise.race([
          pageRefresh,
          new Promise<void>((resolve) => window.setTimeout(resolve, 15_000)),
        ]),
      ]);
    } finally {
      pageRefreshWaiter.current = null;
      setRefreshing(false);
    }
  }, [refresh, screen]);

  const pageRefreshComplete = useCallback((version: number) => {
    if (pageRefreshWaiter.current?.version === version) {
      pageRefreshWaiter.current.resolve();
      pageRefreshWaiter.current = null;
    }
  }, []);

  const applyProxyStatus = useCallback((proxy: ProxyStatus) => {
    // Invalidate a status request that started before the lifecycle command.
    // The command result is the authoritative postcondition; waiting for a
    // second background refresh made the Today button appear unchanged and
    // invited users to click Start/Stop twice.
    setStatus((current) => {
      if (!shouldApplyProxyLifecycle(current.proxy, proxy)) {
        return current;
      }
      statusLoadGeneration.current += 1;
      return { ...current, proxy };
    });
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void api.subscribeProxyLifecycle((proxy) => {
      applyProxyStatus(proxy);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [applyProxyStatus]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    const timer = window.setInterval(() => {
      if (isUserPresent()) void refresh();
    }, 60_000);
    const stopPresence = onPresenceChange((present) => {
      if (present) void refresh();
    });
    return () => {
      window.clearInterval(timer);
      stopPresence();
    };
  }, [refresh]);

  const updateInProgress = ["downloading", "verifying", "applying", "validating"]
    .includes(status.updates?.desktop.phase ?? "");
  useEffect(() => {
    if (updatesOpen || !updateInProgress) return;
    let active = true;
    let polling = false;
    const poll = async () => {
      if (polling || !isUserPresent()) return;
      polling = true;
      try {
        const updates = await api.getUpdateStatus();
        if (active) setStatus((current) => ({ ...current, updates }));
      } finally { polling = false; }
    };
    // Keep an in-flight progress ring current when the panel is closed.
    // Idle status uses the normal refresh.
    const timer = window.setInterval(() => { void poll().catch(() => {}); }, 1000);
    return () => { active = false; window.clearInterval(timer); };
  }, [updatesOpen, updateInProgress]);

  useEffect(() => {
    // Hidden drops the decorative layers too; visible with nobody at it
    // keeps the page as it looks and only stops animating.
    const updatePerformanceMode = (present = isUserPresent()) => {
      document.documentElement.dataset.performance =
        document.visibilityState !== "visible" ? "low" : present ? "normal" : "idle";
    };
    updatePerformanceMode();
    return onPresenceChange(updatePerformanceMode);
  }, []);

  /* registry.ts 一直宣稱鍵盤捷徑從它讀，但其實從來沒接上。 */
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (!event.ctrlKey && !event.metaKey) return;
      const index = Number(event.key) - 1;
      if (!Number.isInteger(index)) return;
      const target = SCREENS[index];
      if (!target) return;
      event.preventDefault();
      navigate(target.id);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [navigate]);

  return (
    <>
      {/* 大氣層。順序就是堆疊順序：天光 → 光斑 → 鏡頭光 → 紙紋。
          全部在 .shell 底下，所以紙紋會從半透明的卡片裡透出來，
          但不會糊到文字。 */}
      <div className="sky" aria-hidden="true">
        <div className="bokeh bokeh--a" />
        <div className="bokeh bokeh--b" />
        <div className="bokeh bokeh--c" />
      </div>
      <div className="leak" aria-hidden="true" />
      <div className="grain" aria-hidden="true" />

      <div className="shell">
        <StatusBar
          status={status}
          refreshing={refreshing}
          refreshError={refreshError}
          onRefresh={() => void manualRefresh()}
          onOpenUpdates={() => setUpdatesOpen(true)}
        />

        <Rail
          active={screen}
          onNavigate={navigate}
          onOpenUpdates={() => setUpdatesOpen(true)}
          attention={attention(status)}
          updateAttention={(status.updates?.attention ?? "none") !== "none"}
        />

        <main className="canvas" ref={canvas}>
          {mountedScreens.has("today") ? (
            <div className="screen-slot" hidden={screen !== "today"}>
            <Today
              proxy={status.proxy}
              overview={status.overview}
              onNavigate={navigate}
              onChanged={() => void refresh()}
              onProxyChanged={applyProxyStatus}
              refreshVersion={refreshVersions.today ?? 0}
              onRefreshComplete={pageRefreshComplete}
              active={screen === "today"}
            />
            </div>
          ) : null}
          {mountedScreens.has("models") ? (
            <div className="screen-slot" hidden={screen !== "models"}>
            <Models
              active={screen === "models"}
              onChanged={() => void refresh()}
              refreshVersion={refreshVersions.models ?? 0}
              onRefreshComplete={pageRefreshComplete}
            />
            </div>
          ) : null}
          {mountedScreens.has("log") ? (
            <div className="screen-slot" hidden={screen !== "log"}>
            <Log
              refreshVersion={refreshVersions.log ?? 0}
              onRefreshComplete={pageRefreshComplete}
              active={screen === "log"}
            />
            </div>
          ) : null}
          {mountedScreens.has("settings") ? (
            <div className="screen-slot" hidden={screen !== "settings"}>
            <Settings
              onChanged={() => void refresh()}
              refreshVersion={refreshVersions.settings ?? 0}
              onRefreshComplete={pageRefreshComplete}
            />
            </div>
          ) : null}
        </main>

        <UpdatePanel
          open={updatesOpen}
          snapshot={status.updates ?? null}
          onChanged={(updates) => setStatus((current) => ({ ...current, updates }))}
          onClose={() => setUpdatesOpen(false)}
        />
      </div>
    </>
  );
}
