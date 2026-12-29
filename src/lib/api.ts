/**
 * Tauri 指令的唯一入口。
 *
 * 在瀏覽器（`pnpm dev:renderer`）跑時沒有 Tauri runtime，這裡會退回 mock，
 * 讓 UI 可以完全獨立於 Rust 端開發與測試。接線時只要把 mock 拿掉即可，
 * 呼叫端一行都不用改。
 */
import type {
  CodexOAuthAccount,
  CodexOAuthDeviceLogin,
  CodexOAuthStatus,
  QuotaPoolSettings,
  QuotaPoolStatus,
  ChatFallbackSettings,
  CodexResetCredits,
  CodexResetResult,
  ContextBudget,
  GrokAccountStatus,
  GrokModelCatalog,
  GrokLoginStatus,
  Overview,
  ProviderOverview,
  ProbeResult,
  ProxyStatus,
  QuotaSnapshot,
  RequestLog,
  BootTelemetry,
  UsageActivity,
  SessionStatus,
  ModelRoute,
  CatalogStatus,
  InsecureHttpPolicy,
  RestoreResult,
  RuntimeStatus,
  CatalogVersion,
  RestartResult,
  Route,
  WebSearchProbeResult,
  WebSearchSettings,
  WebSearchSettingsView,
  UpdateStatusSnapshot,
  RestartToUpdate,
  UpdateOperation,
  UpdatePreferences,
  UpdateComponent,
  DesktopBridgeStatus,
} from "@/types";
import * as mock from "./mockData";
import { cachedQuery, invalidateCachedQueries } from "./queryCache";
import { PROXY_LIFECYCLE_EVENT } from "./proxyLifecycle";

export { PROXY_LIFECYCLE_EVENT, shouldApplyProxyLifecycle } from "./proxyLifecycle";

/** In-memory cap for the renderer invoke ring. Oldest entries drop first. */
export const INVOKE_RING_CAP = 200;

export type InvokeRingEntry = {
  cmd: string;
  ok: boolean;
  error?: string;
  at: number;
  durationMs?: number;
};

const invokeRing: InvokeRingEntry[] = [];

export function recordInvokeResult(
  cmd: string,
  ok: boolean,
  error?: string,
  at = Date.now(),
  durationMs?: number,
): void {
  invokeRing.push({ cmd, ok, ...(error ? { error } : {}), at, ...(durationMs == null ? {} : { durationMs }) });
  if (invokeRing.length > INVOKE_RING_CAP) {
    invokeRing.splice(0, invokeRing.length - INVOKE_RING_CAP);
  }
}

/** Newest-last snapshot of every `call()` success and failure. */
export function getInvokeRing(): InvokeRingEntry[] {
  return invokeRing.slice();
}

export function resetInvokeRing(): void {
  invokeRing.length = 0;
}

function hasTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function afterSettingsChange<T>(promise: Promise<T>): Promise<T> {
  return promise.then((value) => {
    invalidateCachedQueries();
    return value;
  });
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const at = Date.now();
  const startedAt = performance.now();
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    const result = await invoke<T>(cmd, args);
    recordInvokeResult(cmd, true, undefined, at, performance.now() - startedAt);
    return result;
  } catch (cause) {
    const error = cause instanceof Error ? cause.message : String(cause);
    recordInvokeResult(cmd, false, error, at, performance.now() - startedAt);
    throw cause;
  }
}

/** mock 走一小段延遲，才看得出 loading 狀態設計得對不對 */
function delay<T>(value: T, ms = 220): Promise<T> {
  return new Promise((resolve) => setTimeout(() => resolve(value), ms));
}

function previewLayer(component: UpdateComponent, applyCondition: string): import("@/types").LayerStatus {
  return {
    component,
    currentVersion: "0.2.9",
    availableVersion: null,
    stagedVersion: null,
    channel: "stable",
    phase: "idle",
    applyCondition,
    releaseNotes: null,
    failureReason: null,
    operationId: null,
    targetVersion: null,
    downloadBytes: 0,
    downloadTotal: 0,
    liveAutoUpdate: false,
  };
}

function previewUpdateStatus(): UpdateStatusSnapshot {
  return {
    desktop: previewLayer("desktop", "restartVellum"),
    preferences: { channel: "stable", autoCheck: true, autoDownload: true },
    liveAutoUpdate: false,
    attention: "none",
    checkedAt: null,
    restartSchedule: null,
  };
}

export const api = {
  getCodexOAuthStatus(): Promise<CodexOAuthStatus> {
    if (!hasTauri()) {
      return delay(mock.codexOAuthStatus());
    }
    return call<CodexOAuthStatus>("get_codex_oauth_status");
  },

  startCodexOAuthLogin(): Promise<CodexOAuthDeviceLogin> {
    if (!hasTauri()) {
      return delay({
        deviceCode: "mock-device",
        userCode: "ABCD-EFGH",
        verificationUri: "https://auth.openai.com/codex/device",
        expiresIn: 900,
        interval: 5,
      });
    }
    return call<CodexOAuthDeviceLogin>("start_codex_oauth_login");
  },

  pollCodexOAuthLogin(deviceCode: string): Promise<CodexOAuthAccount | null> {
    if (!hasTauri()) return delay(null);
    return call<CodexOAuthAccount | null>("poll_codex_oauth_login", { deviceCode });
  },

  setDefaultCodexOAuthAccount(accountId: string): Promise<CodexOAuthStatus> {
    if (!hasTauri()) return this.getCodexOAuthStatus();
    return call<CodexOAuthStatus>("set_default_codex_oauth_account", { accountId });
  },

  removeCodexOAuthAccount(accountId: string): Promise<CodexOAuthStatus> {
    if (!hasTauri()) return this.getCodexOAuthStatus();
    return call<CodexOAuthStatus>("remove_codex_oauth_account", { accountId });
  },

  logoutCodexOAuth(): Promise<CodexOAuthStatus> {
    if (!hasTauri()) return this.getCodexOAuthStatus();
    return call<CodexOAuthStatus>("logout_codex_oauth");
  },

  refreshCodexOAuth(): Promise<CodexOAuthStatus> {
    if (!hasTauri()) return this.getCodexOAuthStatus();
    return call<CodexOAuthStatus>("refresh_codex_oauth");
  },

  getCodexOAuthResetCredits(accountId: string): Promise<CodexResetCredits> {
    if (!hasTauri()) return delay(mock.resetCredits(accountId), 320);
    return call<CodexResetCredits>("get_codex_oauth_reset_credits", { accountId });
  },

  consumeCodexOAuthReset(accountId: string, creditId: string): Promise<CodexResetResult> {
    if (!hasTauri()) return delay({ code: "reset", windowsReset: 1 });
    return call<CodexResetResult>("consume_codex_oauth_reset", { accountId, creditId });
  },

  getCodexOAuthAccountQuota(accountId: string, forceRefresh = false): Promise<QuotaSnapshot[]> {
    if (!hasTauri()) return delay([]);
    return call<QuotaSnapshot[]>("get_codex_oauth_account_quota", { accountId, forceRefresh });
  },

  triggerCodexOAuthFiveHourWindow(accountId: string): Promise<void> {
    if (!hasTauri()) return delay(undefined, 320);
    return call<void>("trigger_codex_oauth_five_hour_window", { accountId });
  },

  getGrokAccountStatus(): Promise<GrokAccountStatus> {
    if (!hasTauri()) {
      return delay({ authenticated: false, defaultAccountId: null, accounts: [] });
    }
    return call<GrokAccountStatus>("get_grok_account_status");
  },

  startGrokAccountLogin(): Promise<GrokLoginStatus> {
    if (!hasTauri()) {
      return delay({
        loginId: "mock-grok-login",
        state: "waiting",
        account: null,
        error: null,
      });
    }
    return call<GrokLoginStatus>("start_grok_account_login");
  },

  pollGrokAccountLogin(loginId: string): Promise<GrokLoginStatus> {
    if (!hasTauri()) {
      return delay({ loginId, state: "waiting", account: null, error: null });
    }
    return call<GrokLoginStatus>("poll_grok_account_login", { loginId });
  },

  cancelGrokAccountLogin(loginId: string): Promise<GrokLoginStatus> {
    if (!hasTauri()) {
      return delay({ loginId, state: "cancelled", account: null, error: null });
    }
    return call<GrokLoginStatus>("cancel_grok_account_login", { loginId });
  },

  setDefaultGrokAccount(accountId: string): Promise<GrokAccountStatus> {
    if (!hasTauri()) return this.getGrokAccountStatus();
    return call<GrokAccountStatus>("set_default_grok_account", { accountId });
  },

  refreshGrokAccount(accountId: string): Promise<GrokAccountStatus> {
    if (!hasTauri()) return this.getGrokAccountStatus();
    return call<GrokAccountStatus>("refresh_grok_account", { accountId });
  },

  removeGrokAccount(accountId: string): Promise<GrokAccountStatus> {
    if (!hasTauri()) return this.getGrokAccountStatus();
    return call<GrokAccountStatus>("remove_grok_account", { accountId });
  },

  getGrokAccountQuota(
    accountId: string,
    routeId?: string,
    forceRefresh = false,
  ): Promise<QuotaSnapshot[]> {
    if (!hasTauri()) return delay([]);
    return call<QuotaSnapshot[]>("get_grok_account_quota", {
      accountId,
      routeId,
      forceRefresh,
    });
  },

  refreshGrokModelCatalog(routeId: string): Promise<GrokModelCatalog> {
    if (!hasTauri()) {
      return delay({ models: ["grok-4.6", "grok-4.5"], defaultModel: "grok-4.6" });
    }
    return call<GrokModelCatalog>("refresh_grok_model_catalog", { routeId });
  },

  getOverview(forceRefresh = false): Promise<Overview> {
    if (!hasTauri()) return delay(mock.overview());
    return cachedQuery("overview", () => call<Overview>("get_overview", { forceRefresh }), {
      bypass: forceRefresh,
    });
  },

  listRoutes(): Promise<Route[]> {
    if (!hasTauri()) return delay(mock.routes());
    return cachedQuery("routes", () => call<Route[]>("list_routes"), { ttlMs: 30_000 });
  },

  getCodexQuotaPool(): Promise<QuotaPoolStatus> {
    if (!hasTauri()) {
      return delay({
        enabled: false,
        strategy: "rank",
        members: [],
        activeAccountId: null,
      });
    }
    return call<QuotaPoolStatus>("get_codex_quota_pool");
  },

  setCodexQuotaPool(settings: QuotaPoolSettings): Promise<QuotaPoolStatus> {
    if (!hasTauri()) return delay({ ...settings, activeAccountId: null });
    return call<QuotaPoolStatus>("set_codex_quota_pool", { settings });
  },

  getChatFallbackSettings(): Promise<ChatFallbackSettings> {
    if (!hasTauri()) return delay({ enabled: false });
    return call<ChatFallbackSettings>("get_chat_fallback_settings");
  },

  setChatFallbackSettings(settings: ChatFallbackSettings): Promise<ChatFallbackSettings> {
    if (!hasTauri()) return delay(settings);
    return call<ChatFallbackSettings>("set_chat_fallback_settings", { settings });
  },

  refreshOpenCodeModelCatalogs(): Promise<Route[]> {
    if (!hasTauri()) return delay(mock.routes());
    return afterSettingsChange(call<Route[]>("refresh_opencode_model_catalogs"));
  },

  selectRoute(routeId: string): Promise<void> {
    if (!hasTauri()) return delay(undefined);
    return afterSettingsChange(call<void>("select_route", { routeId }));
  },

  probeEndpoint(endpoint: string, apiKey?: string): Promise<ProbeResult> {
    if (!hasTauri()) return delay(mock.probe(endpoint), 900);
    return call<ProbeResult>("probe_endpoint", { endpoint, apiKey });
  },

  discoverEndpointModels(endpoint: string, apiKey?: string): Promise<ProbeResult> {
    if (!hasTauri()) {
      const result = mock.probe(endpoint);
      return delay({
        ...result,
        wire: null,
        streaming: false,
        reasoning: false,
        serverSideResume: false,
        modelCapabilities: result.modelCapabilities.map((capability) => ({
          ...capability,
          wire: null,
          streaming: null,
          toolCalling: null,
          probeVersion: null,
        })),
        needsInput: ["model"],
      }, 200);
    }
    return call<ProbeResult>("discover_endpoint_models", { endpoint, apiKey });
  },

  probeEndpointModel(endpoint: string, model: string, apiKey?: string): Promise<import("../types").ModelCapability> {
    if (!hasTauri()) {
      const result = mock.probe(endpoint);
      const capability = result.modelCapabilities.find((item) => item.model === model);
      if (!capability) return Promise.reject(new Error(`Model ${model} was not discovered`));
      return delay({ ...capability, toolCalling: true, probeVersion: 4 }, 500);
    }
    return call<import("../types").ModelCapability>("probe_endpoint_model", {
      endpoint,
      model,
      apiKey,
    });
  },

  createRoute(
    name: string,
    baseUrl: string,
    model: string,
    wire: "responses" | "chat",
    streaming: boolean,
    reasoning: boolean,
    serverSideResume: boolean,
    apiKey?: string,
    providerKind: "official" | "openAiCompatible" | "grokCli" = "openAiCompatible",
    models?: string[],
    selectedModels?: string[],
    contextWindow?: number | null,
    modelCapabilities?: import("../types").ModelCapability[],
  ): Promise<Route[]> {
    if (!hasTauri()) return delay(mock.routes());
    return afterSettingsChange(call<Route[]>("create_route", {
      input: {
        name,
        baseUrl,
        model,
        wire,
        streaming,
        reasoning,
        serverSideResume,
        apiKey,
        providerKind,
        models,
        selectedModels,
        contextWindow,
        modelCapabilities,
      },
    }));
  },

  reprobeRouteModelCapability(routeId: string, model: string): Promise<import("../types").ModelCapability> {
    if (!hasTauri()) {
      const route = mock.routes().find((candidate) => candidate.id === routeId);
      const capability = route?.modelCapabilities.find((item) => item.model === model);
      if (!capability) return Promise.reject(new Error(`Model ${model} was not discovered`));
      return delay({ ...capability, toolCalling: true, probeVersion: 4 }, 500);
    }
    return call<import("../types").ModelCapability>("reprobe_route_model_capability", {
      routeId,
      model,
    });
  },

  listModelRoutes(): Promise<ModelRoute[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().flatMap((route) =>
          (route.providerKind === "official"
            ? route.models
            : (route.selectedModels ?? route.models)
          ).map((model) => ({
            ...(() => {
              const capability = route.modelCapabilities.find(
                (item) => item.model.toLowerCase() === model.toLowerCase(),
              );
              return {
                contextWindow: capability?.contextWindow ?? route.contextWindow,
                wire: capability?.wire ?? route.wire,
                reasoning: capability?.reasoning ?? route.reasoning,
                streaming: capability?.streaming ?? route.streaming,
                reasoningEfforts: capability?.reasoningEfforts ?? [],
                defaultReasoningEffort: capability?.defaultReasoningEffort ?? null,
                reasoningEffortTransport: capability?.reasoningEffortTransport ?? "none",
              };
            })(),
            catalogId: route.providerKind === "official" ? model : `${route.id}:${model}`,
            displayName: route.providerKind === "official" ? model : `[${route.name}] ${model}`,
            routeId: route.id,
            upstreamModel: model,
          })),
        ),
      );
    }
    return cachedQuery("model-routes", () => call<ModelRoute[]>("list_model_routes"), { ttlMs: 30_000 });
  },

  reprobeRouteCapabilities(routeId: string): Promise<import("../types").RouteReprobeReport> {
    if (!hasTauri()) {
      const route = mock.routes().find((candidate) => candidate.id === routeId);
      const targeted = route?.selectedModels ?? route?.models ?? [];
      return delay(
        {
          discovered: route?.models.length ?? 0,
          targeted: targeted.length,
          succeeded: targeted.length,
          failed: 0,
          skipped: 0,
          errors: [],
        },
        900,
      );
    }
    return call<import("../types").RouteReprobeReport>("reprobe_route_capabilities", { routeId });
  },

  getProviderOverviews(forceRefresh = false): Promise<ProviderOverview[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) => ({
          route,
          appliedToRunningProxy: route.enabled,
          quota: null,
          /* 刻意給不同形狀：一家有週額度、一家完全沒有額度可查、一家快用完 ——
             現況頁的「最先擋住你的」要能被這三種情況考驗到。 */
          quotaWindows: mock.quotaWindowsFor(route.id),
          quotaError: route.id === "weikuwu" ? null : null,
          models: (route.providerKind === "official"
            ? route.models
            : (route.selectedModels ?? route.models)
          ).map((model) => ({
            catalogId: route.providerKind === "official" ? model : `${route.id}:${model}`,
            displayName: model,
            upstreamModel: model,
            contextWindow: route.contextWindow,
            effectiveWindow: Math.floor((route.contextWindow ?? 121_600) * 0.95),
            reasoning: route.reasoning,
            streaming: route.streaming,
          })),
          latestInputTokens: mock.activityFor(route.id).latestInputTokens,
          turns: mock.activityFor(route.id).turns,
          firstByteMs: mock.activityFor(route.id).firstByteMs,
        })),
      );
    }
    return cachedQuery(
      "provider-overviews",
      () => call<ProviderOverview[]>("get_provider_overviews", { forceRefresh }),
      { bypass: forceRefresh },
    );
  },

  getContextBudget(catalogId: string): Promise<ContextBudget> {
    if (!hasTauri()) return delay(mock.budget(catalogId));
    return call<ContextBudget>("get_context_budget", { catalogId });
  },

  setBudgetOverride(catalogId: string, tokens: number | null): Promise<ContextBudget> {
    if (!hasTauri()) return delay(mock.budget(catalogId, tokens));
    return call<ContextBudget>("set_budget_override", { catalogId, tokens });
  },

  /**
   * 目前的工作階段。
   *
   * 需要新的 Rust 指令 `get_sessions`。資料其實已經在 `response_history` 裡：
   * `conversation_key` 是身分、`created_at` 是最後活動，逐筆 token 也有 ——
   * 要做的是按 conversation_key 聚合，補上該線路的模型與視窗大小。
   * 若能一併帶出 Codex 的工作目錄，就填進 `label`（那才是人看得懂的識別）。
   */
  listSessions(): Promise<SessionStatus[]> {
    if (!hasTauri()) return delay(mock.sessions(), 240);
    return cachedQuery("sessions", () => call<SessionStatus[]>("get_sessions"), { ttlMs: 15_000 });
  },

  getWebSearchSettings(): Promise<WebSearchSettingsView> {
    if (!hasTauri()) return delay(mock.webSearchSettings());
    return call<WebSearchSettingsView>("get_web_search_settings");
  },

  /**
   * 金鑰不走設定往返：`braveApiKey` 只有在要換一把新的時候才送，
   * `clearBraveApiKey` 才是移除。兩個都不給就是「不要動已保存的那把」——
   * 把空字串當成「清掉」會讓每次改別的欄位都順手刪掉金鑰。
   */
  setWebSearchSettings(
    settings: WebSearchSettings,
    options: { braveApiKey?: string; clearBraveApiKey?: boolean } = {},
  ): Promise<WebSearchSettingsView> {
    if (!hasTauri()) {
      return delay({
        settings,
        hasBraveApiKey: options.clearBraveApiKey
          ? false
          : Boolean(options.braveApiKey?.trim()) || mock.webSearchSettings().hasBraveApiKey,
      });
    }
    return call<WebSearchSettingsView>("set_web_search_settings", {
      request: {
        settings,
        braveApiKey: options.braveApiKey,
        clearBraveApiKey: options.clearBraveApiKey ?? false,
      },
    });
  },

  probeWebSearch(query?: string): Promise<WebSearchProbeResult> {
    if (!hasTauri()) {
      return delay({ output: "ok: 8 results", resultCount: 8 }, 700);
    }
    return call<WebSearchProbeResult>("probe_web_search", { query });
  },

  refreshQuota(routeId: string): Promise<Overview> {
    if (!hasTauri()) return delay(mock.overview(), 600);
    return call<Overview>("refresh_quota", { routeId });
  },

  /**
   * One page of request rows. Event lists stay independently capped on the
   * backend; do not pass the retention window as `limit`.
   */
  getRequestLog(options?: {
    limit?: number;
    offset?: number;
    failedOnly?: boolean;
    routeId?: string;
    focusEntryId?: number;
  }): Promise<RequestLog> {
    const limit = options?.limit ?? 20;
    const offset = options?.offset ?? 0;
    if (!hasTauri()) {
      const full = mock.requestLog();
      const failedOnly = options?.failedOnly === true;
      const routeId = options?.routeId;
      const filtered = full.entries.filter(
        (entry) =>
          (!failedOnly || entry.status >= 400) &&
          (!routeId || entry.routeId === routeId),
      );
      const entries = filtered.slice(offset, offset + limit);
      return delay({
        ...full,
        entries,
        entryTotal: filtered.length,
        entryOffset: offset,
        entryRoutes: [...new Map(full.entries.map((entry) => [entry.routeId, { routeId: entry.routeId, provider: entry.provider }])).values()],
      });
    }
    return call<RequestLog>("get_request_log", {
      limit,
      offset,
      failedOnly: options?.failedOnly ?? false,
      routeId: options?.routeId,
      focusEntryId: options?.focusEntryId,
    });
  },

  getBootTelemetry(): Promise<BootTelemetry | null> {
    if (!hasTauri()) return delay(mock.bootTelemetry());
    return call<BootTelemetry | null>("get_boot_telemetry", {});
  },

  getUsageActivity(): Promise<UsageActivity> {
    if (!hasTauri()) return delay(mock.usageActivity());
    return call<UsageActivity>("get_usage_activity");
  },


  setRouteEnabled(routeId: string, enabled: boolean): Promise<Route[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) =>
          route.id === routeId ? { ...route, enabled } : route,
        ),
      );
    }
    return afterSettingsChange(call<Route[]>("set_route_enabled", { routeId, enabled }));
  },

  setRouteInsecureHttpPolicy(
    routeId: string,
    policy: InsecureHttpPolicy,
  ): Promise<Route[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) =>
          route.id === routeId ? { ...route, insecureHttpPolicy: policy } : route,
        ),
      );
    }
    return call<Route[]>("set_route_insecure_http_policy", { routeId, policy });
  },

  setRouteModels(routeId: string, models: string[]): Promise<Route[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) =>
          route.id === routeId ? { ...route, selectedModels: models } : route,
        ),
      );
    }
    return afterSettingsChange(call<Route[]>("set_route_models", { routeId, models }));
  },

  setRouteName(routeId: string, name: string): Promise<Route[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) => (route.id === routeId ? { ...route, name } : route)),
      );
    }
    return afterSettingsChange(call<Route[]>("set_route_name", { routeId, name }));
  },

  setModelDisplayName(routeId: string, model: string, name: string): Promise<Route[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) => {
          if (route.id !== routeId) return route;
          const displayName = name.trim() || null;
          const existing = route.modelCapabilities.find(
            (capability) => capability.model.toLowerCase() === model.toLowerCase(),
          );
          return {
            ...route,
            modelCapabilities: existing
              ? route.modelCapabilities.map((capability) =>
                  capability === existing ? { ...capability, displayName } : capability,
                )
              : [
                  ...route.modelCapabilities,
                  { model, contextWindow: null, wire: null, streaming: null, reasoning: null, probeVersion: null, displayName },
                ],
          };
        }),
      );
    }
    return call<Route[]>("set_model_display_name", { routeId, model, name });
  },

  setModelVision(routeId: string, model: string, vision: boolean): Promise<Route[]> {
    if (!hasTauri()) {
      return delay(
        mock.routes().map((route) => {
          if (route.id !== routeId) return route;
          const existing = route.modelCapabilities.find(
            (capability) => capability.model.toLowerCase() === model.toLowerCase(),
          );
          return {
            ...route,
            modelCapabilities: existing
              ? route.modelCapabilities.map((capability) =>
                  capability === existing ? { ...capability, vision } : capability,
                )
              : [
                  ...route.modelCapabilities,
                  { model, contextWindow: null, wire: null, streaming: null, reasoning: null, probeVersion: null, vision },
                ],
          };
        }),
      );
    }
    return afterSettingsChange(call<Route[]>("set_model_vision", { routeId, model, vision }));
  },

  deleteRoute(routeId: string): Promise<Route[]> {
    if (!hasTauri()) return delay(mock.routes().filter((route) => route.id !== routeId));
    return afterSettingsChange(call<Route[]>("delete_route", { routeId }));
  },

  getProxyStatus(): Promise<ProxyStatus> {
    if (!hasTauri()) {
      return delay({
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
      });
    }
    return call<ProxyStatus>("get_proxy_status");
  },

  /**
   * Generation-keyed Start/Stop stages. The UI applies only the current
   * generation and must not wait for the 60s status poll.
   */
  async subscribeProxyLifecycle(
    onStatus: (status: ProxyStatus) => void,
  ): Promise<() => void> {
    if (!hasTauri()) {
      return () => undefined;
    }
    const { listen } = await import("@tauri-apps/api/event");
    const unlisten = await listen<ProxyStatus>(PROXY_LIFECYCLE_EVENT, (event) => {
      onStatus(event.payload);
    });
    return unlisten;
  },

  getCatalogStatus(): Promise<CatalogStatus> {
    if (!hasTauri()) {
      return delay({ proxyRunning: false, injectedModelIds: [] });
    }
    return cachedQuery("catalog-status", () => call<CatalogStatus>("get_catalog_status"));
  },

  startProxy(): Promise<ProxyStatus> {
    if (!hasTauri()) {
      return delay({
        running: true,
        baseUrl: "http://127.0.0.1:15721/v1",
        catalogPath: "mock/vellum-model-catalog.json",
        codexManaged: true,
        lastError: null,
        notice: null,
        phase: "running",
        operationId: "op_mock",
        generation: 1,
        stage: null,
        stageElapsedMs: null,
      });
    }
    return afterSettingsChange(call<ProxyStatus>("start_proxy"));
  },

  stopProxyAndRestore(): Promise<ProxyStatus> {
    if (!hasTauri()) {
      return delay({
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
      });
    }
    return afterSettingsChange(call<ProxyStatus>("stop_proxy_and_restore"));
  },

  async repairCodexConfig(): Promise<RestoreResult> {
    if (!hasTauri()) {
      return {
        status: await this.stopProxyAndRestore(),
        changed: true,
        cleared: [
          "已停止 Vellum 本機 Proxy",
          "已還原 Codex 的供應商設定與代理網址",
          "已移除 Vellum 加進模型選單的項目",
        ],
        preserved: ["登入憑證", "聊天紀錄與工作階段", "專案分組與工作區資料"],
      };
    }
    return afterSettingsChange(call<RestoreResult>("repair_codex_config"));
  },

  exitVellum(): Promise<void> {
    if (!hasTauri()) return delay(undefined);
    return call<void>("exit_vellum");
  },

  getRuntimeStatus(): Promise<RuntimeStatus> {
    if (!hasTauri()) {
      return delay({
        proxyRunning: false,
        codexManaged: false,
        activeRequests: 0,
        draining: false,
        restartRequired: false,
        restartReasons: [],
        liveApplied: [],
        activeCatalogVersion: null,
      });
    }
    return call<RuntimeStatus>("get_runtime_status");
  },

  beginGracefulDrain(): Promise<RuntimeStatus> {
    if (!hasTauri()) return this.getRuntimeStatus().then((status) => ({ ...status, draining: true }));
    return call<RuntimeStatus>("begin_graceful_drain");
  },

  cancelGracefulDrain(): Promise<RuntimeStatus> {
    if (!hasTauri()) return this.getRuntimeStatus();
    return call<RuntimeStatus>("cancel_graceful_drain");
  },

  listCatalogVersions(): Promise<CatalogVersion[]> {
    if (!hasTauri()) return delay([]);
    return call<CatalogVersion[]>("list_catalog_versions");
  },

  rollbackCatalogVersion(versionId: string): Promise<RuntimeStatus> {
    if (!hasTauri()) return this.getRuntimeStatus();
    return call<RuntimeStatus>("rollback_catalog_version", { versionId });
  },

  getUpdateStatus(): Promise<UpdateStatusSnapshot> {
    if (!hasTauri()) return delay(previewUpdateStatus());
    return call<UpdateStatusSnapshot>("get_update_status");
  },
  checkUpdates(component?: UpdateComponent): Promise<UpdateStatusSnapshot> {
    if (!hasTauri()) return delay(previewUpdateStatus());
    return call<UpdateStatusSnapshot>("check_updates", { component });
  },
  setUpdatePreferences(patch: Partial<UpdatePreferences>): Promise<UpdatePreferences> {
    if (!hasTauri()) return delay({ channel: "stable", autoCheck: true, autoDownload: true, ...patch });
    return afterSettingsChange(call<UpdatePreferences>("set_update_preferences", patch));
  },
  downloadUpdate(component: UpdateComponent): Promise<UpdateOperation> {
    if (!hasTauri()) return delay({ operationId: "preview", component, phase: "downloading", targetVersion: null });
    return call<UpdateOperation>("download_update", { component });
  },
  applyUpdate(component: UpdateComponent): Promise<UpdateOperation> {
    if (!hasTauri()) return delay({ operationId: "preview", component, phase: "waitingForRestart", targetVersion: null });
    return call<UpdateOperation>("apply_update", { component });
  },
  /** Installs the staged Vellum update: stops the proxy, starts the installer, and exits. */
  restartToApplyDesktopUpdate(): Promise<UpdateOperation> {
    if (!hasTauri()) return delay({ operationId: "preview", component: "desktop", phase: "applying", targetVersion: null });
    return call<UpdateOperation>("restart_to_apply_desktop_update");
  },
  /** Check, then download what this machine needs; Desktop is staged, not installed. */
  updateVellum(): Promise<UpdateStatusSnapshot> {
    if (!hasTauri()) return delay(previewUpdateStatus());
    return call<UpdateStatusSnapshot>("update_vellum");
  },
  /** Restarts into the staged update now, or once running work has finished. */
  restartToUpdate(): Promise<RestartToUpdate> {
    if (!hasTauri()) return delay("scheduled" as const);
    return call<RestartToUpdate>("restart_to_update");
  },
  cancelScheduledRestart(): Promise<boolean> {
    if (!hasTauri()) return delay(true);
    return call<boolean>("cancel_scheduled_restart");
  },
  cancelUpdateDownload(component: UpdateComponent): Promise<UpdateOperation> {
    if (!hasTauri()) return delay({ operationId: "preview", component, phase: "available", targetVersion: null });
    return call<UpdateOperation>("cancel_update_download", { component });
  },
  rollbackUpdate(component: UpdateComponent): Promise<UpdateOperation> {
    if (!hasTauri()) return delay({ operationId: "preview", component, phase: "rolledBack", targetVersion: null });
    return call<UpdateOperation>("rollback_update", { component });
  },
  /// `force` skips the check for a Codex Desktop turn still in flight. It is
  /// the user's answer to being told one is running, never a default.
  restartCodexSafely(force = false): Promise<RestartResult> {
    if (!hasTauri())
      return delay({ restarted: false, notice: { code: "restartUnavailableInPreview", params: {} } });
    return call<RestartResult>("restart_codex_safely", { force });
  },

  /** 瀏覽器預覽沒有 Codex Desktop，所以永遠是「沒有連線、也不用重啟」。 */
  getDesktopBridgeStatus(): Promise<DesktopBridgeStatus> {
    if (!hasTauri()) {
      return delay({
        restartRequired: false,
        serving: false,
        bridgeState: null,
        bridgePid: null,
        officialChildPid: null,
        officialCodexExecutable: null,
        blockers: [],
      });
    }
    return call<DesktopBridgeStatus>("get_desktop_bridge_status");
  },

  exportVellumLogs(): Promise<string> {
    if (!hasTauri()) return Promise.reject(new Error("Vellum Desktop required"));
    return call<string>("export_vellum_logs");
  },

};
