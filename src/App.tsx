import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { api, recordInvokeResult } from "@/lib/api";
import {
  buildOnboardingConnections,
  codexCompatibleProbeModels,
  markOnboardingCompleted,
  shouldShowOnboarding,
} from "@/lib/onboarding";
import { EMPTY_STATUS, attention, type SystemStatus } from "@/lib/status";
import { Rail } from "@/components/Rail";
import { StatusBar } from "@/components/StatusBar";
import { UpdatePanel } from "@/components/UpdateCards";
import { Log } from "@/screens/Log";
import { Models } from "@/screens/Models";
import {
  Onboarding,
  type ConnectKind,
  type CustomEndpointDraft,
  type OnboardingConnection,
} from "@/screens/Onboarding";
import { Settings } from "@/screens/Settings";
import { Today } from "@/screens/Today";
import { accessibleScreen, SCREENS, type ScreenId } from "@/screens/registry";
import { shouldApplyProxyLifecycle } from "@/lib/proxyLifecycle";
import { isUserPresent, onPresenceChange } from "@/lib/presence";
import type { ProxyStatus } from "@/types";

function emptyOnboardingConnections(): Record<ConnectKind, OnboardingConnection> {
  return {
    chatgpt: { accounts: [], pending: null },
    grok: { accounts: [], pending: null },
    custom: { accounts: [], pending: null },
  };
}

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
  const [onboardingComplete, setOnboardingComplete] = useState(
    () => !shouldShowOnboarding(window.localStorage),
  );
  const [onboardingStep, setOnboardingStep] = useState(0);
  const [onboardingConnections, setOnboardingConnections] = useState(emptyOnboardingConnections);
  const [onboardingBusy, setOnboardingBusy] = useState<ConnectKind | null>(null);
  const [onboardingError, setOnboardingError] = useState<string | null>(null);
  const [onboardingProxyBusy, setOnboardingProxyBusy] = useState(false);
  const oauthPollGeneration = useRef(0);
  const grokPollGeneration = useRef(0);
  const grokLoginId = useRef<string | null>(null);

  const navigate = useCallback((requested: ScreenId) => {
    const next = accessibleScreen(requested);
    if (next === screen) return;
    const startedAt = performance.now();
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

  const reloadOnboardingConnections = useCallback(async () => {
    const statusGeneration = ++statusLoadGeneration.current;
    const [routesResult, oauthResult, grokResult, proxyResult] = await Promise.allSettled([
      api.listRoutes(),
      api.getCodexOAuthStatus(),
      api.getGrokAccountStatus(),
      api.getProxyStatus(),
    ]);
    const routes = routesResult.status === "fulfilled" ? routesResult.value : [];
    const oauth = oauthResult.status === "fulfilled" ? oauthResult.value : null;
    const grok = grokResult.status === "fulfilled" ? grokResult.value : null;
    const next = buildOnboardingConnections(
      routes,
      oauth,
      grok,
      t("onboarding.connect.grokUnavailable"),
    );
    setOnboardingConnections((current) => ({
      chatgpt: { ...next.chatgpt, pending: current.chatgpt.pending },
      grok: { ...next.grok, pending: current.grok.pending },
      custom: next.custom,
    }));
    if (
      proxyResult.status === "fulfilled" &&
      statusGeneration === statusLoadGeneration.current
    ) {
      setStatus((current) => ({ ...current, proxy: proxyResult.value }));
    }
  }, [t]);

  useEffect(() => {
    if (onboardingComplete) return;
    void reloadOnboardingConnections();
    return () => {
      oauthPollGeneration.current += 1;
      grokPollGeneration.current += 1;
    };
  }, [onboardingComplete, reloadOnboardingConnections]);

  const connectOnboardingProvider = useCallback(async (kind: ConnectKind) => {
    if (kind === "custom") return;
    setOnboardingBusy(kind);
    setOnboardingError(null);
    if (kind === "chatgpt") {
      const generation = ++oauthPollGeneration.current;
      try {
        const login = await api.startCodexOAuthLogin();
        setOnboardingConnections((current) => ({
          ...current,
          chatgpt: {
            ...current.chatgpt,
            pending: { code: login.userCode, uri: login.verificationUri },
          },
        }));
        const deadline = Date.now() + login.expiresIn * 1000;
        while (generation === oauthPollGeneration.current && Date.now() < deadline) {
          await new Promise((resolve) => window.setTimeout(resolve, login.interval * 1000));
          if (generation !== oauthPollGeneration.current) return;
          if (await api.pollCodexOAuthLogin(login.deviceCode)) {
            setOnboardingConnections((current) => ({
              ...current,
              chatgpt: { ...current.chatgpt, pending: null },
            }));
            await reloadOnboardingConnections();
            return;
          }
        }
        throw new Error(t("models.ui.errors.oauthExpired"));
      } catch (cause) {
        if (generation === oauthPollGeneration.current) setOnboardingError(String(cause));
      } finally {
        if (generation === oauthPollGeneration.current) setOnboardingBusy(null);
      }
      return;
    }

    const generation = ++grokPollGeneration.current;
    try {
      let login = await api.startGrokAccountLogin();
      grokLoginId.current = login.loginId;
      while (generation === grokPollGeneration.current && login.state === "waiting") {
        await new Promise((resolve) => window.setTimeout(resolve, 1500));
        if (generation !== grokPollGeneration.current) return;
        login = await api.pollGrokAccountLogin(login.loginId);
      }
      if (login.state !== "complete") {
        throw new Error(login.error ?? t("models.ui.grok.loginIncomplete"));
      }
      await reloadOnboardingConnections();
    } catch (cause) {
      if (generation === grokPollGeneration.current) setOnboardingError(String(cause));
    } finally {
      grokLoginId.current = null;
      if (generation === grokPollGeneration.current) setOnboardingBusy(null);
    }
  }, [reloadOnboardingConnections, t]);

  const cancelOnboardingProvider = useCallback(async (kind: ConnectKind) => {
    setOnboardingError(null);
    if (kind === "chatgpt") {
      oauthPollGeneration.current += 1;
      setOnboardingConnections((current) => ({
        ...current,
        chatgpt: { ...current.chatgpt, pending: null },
      }));
      setOnboardingBusy(null);
      return;
    }
    if (kind === "grok") {
      grokPollGeneration.current += 1;
      const loginId = grokLoginId.current;
      grokLoginId.current = null;
      if (loginId) await api.cancelGrokAccountLogin(loginId).catch(() => undefined);
      setOnboardingBusy(null);
    }
  }, []);

  const addOnboardingCustomProvider = useCallback(async (draft: CustomEndpointDraft) => {
    setOnboardingBusy("custom");
    setOnboardingError(null);
    try {
      const result = await api.probeEndpoint(draft.baseUrl, draft.apiKey.trim() || undefined);
      if (!result.reachable) throw new Error(t("models.ui.errors.probeFailed", { detail: draft.baseUrl }));
      const compatible = codexCompatibleProbeModels(result);
      const selected = compatible.map((capability) => capability.model);
      const model = selected[0] ?? result.models[0];
      const wire = compatible[0]?.wire ?? result.wire;
      if (!model) throw new Error(t("models.ui.errors.modelRequired"));
      if (!wire || !selected.length) {
        throw new Error(t("onboarding.connect.codexToolProtocolUnavailable"));
      }
      await api.createRoute(
        draft.name,
        draft.baseUrl,
        model,
        wire,
        result.streaming,
        result.reasoning,
        result.serverSideResume,
        draft.apiKey.trim() || undefined,
        "openAiCompatible",
        result.models,
        selected,
        result.contextWindow,
        result.modelCapabilities,
      );
      await reloadOnboardingConnections();
    } catch (cause) {
      setOnboardingError(String(cause));
    } finally {
      setOnboardingBusy(null);
    }
  }, [reloadOnboardingConnections, t]);

  const startOnboardingProxy = useCallback(async () => {
    setOnboardingProxyBusy(true);
    setOnboardingError(null);
    try {
      const proxy = await api.startProxy();
      // Invalidate an initial/background status read that may have started
      // before the proxy transition. Otherwise its stale `running: false`
      // result can repaint the final onboarding step after a successful start.
      statusLoadGeneration.current += 1;
      setStatus((current) => ({ ...current, proxy }));
    } catch (cause) {
      setOnboardingError(String(cause));
    } finally {
      setOnboardingProxyBusy(false);
    }
  }, []);

  const finishOnboarding = useCallback(() => {
    markOnboardingCompleted(window.localStorage);
    setOnboardingComplete(true);
  }, []);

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

  if (!onboardingComplete) {
    return (
      <Onboarding
        step={onboardingStep}
        onStep={(next) => setOnboardingStep(Math.max(0, Math.min(4, next)))}
        connections={onboardingConnections}
        busy={onboardingBusy}
        error={onboardingError}
        proxyRunning={status.proxy?.running ?? false}
        proxyBusy={onboardingProxyBusy}
        onConnect={(kind) => void connectOnboardingProvider(kind)}
        onCancelConnect={(kind) => void cancelOnboardingProvider(kind)}
        onAddCustom={(draft) => void addOnboardingCustomProvider(draft)}
        onStartProxy={() => void startOnboardingProxy()}
        onFinish={finishOnboarding}
      />
    );
  }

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

        <main className="canvas">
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
