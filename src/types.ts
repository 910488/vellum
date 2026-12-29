/** 與 Rust 端 serde 結構一一對應。改這裡就要改 src-tauri/src/model.rs。 */

export type WireFormat = "responses" | "chat";
export type ProviderKind = "official" | "openAiCompatible" | "grokCli";
export type AuthKind = "chatGpt" | "bearer" | "grokSession" | "none";
export type AccessMode = "credentialed";

/** 上下文視窗數值的來源。決定 UI 顯示哪一層命中。 */
export type BudgetSource =
  | "override" // 使用者手動填的
  | "modelCache" // 供應商自帶的模型快取
  | "catalog" // Codex 型錄 context_window × percent
  | "fallback"; // 保底常數

export type InsecureHttpPolicy =
  | "deny"
  | "allowPrivateNetwork"
  | "allowPublicWithoutCredentials";

export interface Route {
  id: string;
  name: string;
  baseUrl: string;
  model: string;
  wire: WireFormat;
  isCurrent: boolean;
  /** 上游是否自己記住上一輪（Responses 的 store）。false 代表要本地補歷史。 */
  serverSideResume: boolean;
  streaming: boolean;
  reasoning: boolean;
  providerKind: ProviderKind;
  authKind: AuthKind;
  enabled: boolean;
  models: string[];
  selectedModels: string[] | null;
  contextWindow: number | null;
  modelCapabilities: ModelCapability[];
  /** Third-party plaintext HTTP exemption. Older files omit this and load as deny. */
  insecureHttpPolicy?: InsecureHttpPolicy;
}

export interface ModelCapability {
  model: string;
  contextWindow: number | null;
  wire: WireFormat | null;
  streaming: boolean | null;
  reasoning: boolean | null;
  /** True only when the provider returned a typed function call during probing. */
  toolCalling?: boolean | null;
  /** Codex-dialect capability probe version; null means a legacy minimal probe. */
  probeVersion: number | null;
  /** Why verification could not complete; distinct from confirmed text-only support. */
  probeIssue?: string | null;
  /**
   * 這個模型在 Codex 選單裡要叫什麼。純顯示——送給供應商的仍是上游 id，而且
   * 上游 id 是 catalog id 的一半，改名絕不能動它。空的就顯示上游 id。
   */
  displayName?: string | null;
  /**
   * 使用者手動宣告這個模型吃不吃圖片，不是探測出來的：純文字端點收到帶圖的
   * 請求照樣回 200 並讓模型自己編，所以「沒被拒絕」不構成證據。
   */
  vision?: boolean | null;
  supportsPersistedReasoning?: boolean | null;
  supportsServerSideCompaction?: boolean | null;
  supportsStandaloneCompaction?: boolean | null;
  compactThresholdTokens?: number | null;
  reasoningEfforts?: string[];
  defaultReasoningEffort?: string | null;
  reasoningEffortTransport?: ReasoningEffortTransport;
  /** `null` only when `effortProbeStatus` is `"indeterminate"` — see there. */
  effortProbeVersion?: number | null;
  effortProbedAt?: number | null;
  /**
   * 這個模型最後一次 Effort 探測的結果狀態，跟 `reasoningEfforts.length === 0`
   * 分開看：那個空陣列可能是「還沒探測過」「探測完了但這個供應商本來就沒有
   * 分級」，也可能是「探測跑過但被 429／5xx／逾時／provider 忽略未知欄位
   * 卡住，判不出來」——三種意思完全不同，UI 不能都畫成「自動」。
   */
  effortProbeStatus?: EffortProbeStatus;
  /** `effortProbeStatus` 是 `"indeterminate"` 時，機器可讀的原因代碼。 */
  effortProbeIssue?: string | null;
  /**
   * 供應商已經把這個模型退役了。
   * null／undefined 是「不知道」，不是「還在供應」。
   */
  deprecated?: boolean | null;
  /**
   * OpenCode 存取模式。一律是 `credentialed`：OpenCode 的免費模型只開放給
   * OpenCode 自己的 App，Vellum 不提供。
   */
  accessMode?: AccessMode | null;
  /**
   * Chat continuation capabilities. Omitted in older settings and treated as
   * `nativeToolResult` + `none`. Only a probe or live test that observed a
   * provider rejecting a tool-result tail may persist `neutralUserBridge`.
   */
  chatCapabilities?: RuntimeChatCapabilities | null;
  probeAttempts?: ProbeAttempt[];
  lastProbeFailed?: boolean | null;
  lastProbedAt?: number | null;
}

export interface ProbeAttempt {
  stage: string;
  wire?: WireFormat;
  outcome: string;
  status?: number;
  durationMs: number;
  timeout: boolean;
  retryAfter?: number;
  message?: string;
  modelResponseKind?: string;
}

export type ContinuationTail = "nativeToolResult" | "neutralUserBridge";
export type ReasoningReplay = "none" | "toolCallBound";

export interface RuntimeChatCapabilities {
  continuationTail?: ContinuationTail;
  reasoningReplay?: ReasoningReplay;
  maxOutputTokens?: number | null;
  reasoningBudget?: boolean;
}

export type ReasoningEffortTransport =
  | "responses_object"
  | "chat_field"
  | "chat_object"
  | "provider_specific"
  | "none";

/**
 * 跟 `reasoningEfforts.length === 0` 分開看的原因：那個空陣列可能代表三種
 * 完全不同的情況（見 `ModelCapability.effortProbeStatus`），UI 不能都當
 * 「自動」畫。
 */
export type EffortProbeStatus =
  | "not_probed"
  | "not_applicable"
  | "supported"
  | "unsupported"
  | "indeterminate";

export interface CodexOAuthAccount {
  accountId: string;
  workspaceId?: string;
  workspaceName?: string | null;
  planType?: string | null;
  workspaceKind?: "personal" | "business" | "unknown";
  email: string | null;
  authenticatedAt: number;
  isDefault: boolean;
}

export interface CodexOAuthStatus {
  authenticated: boolean;
  defaultAccountId: string | null;
  selectionRevision?: number;
  selectionVerified?: boolean;
  selectedAt?: number | null;
  accounts: CodexOAuthAccount[];
}

export type QuotaPoolStrategy = "rank" | "balanced";

export interface QuotaPoolMember {
  accountId: string;
  inPool: boolean;
  paused: boolean;
  weeklyFloor: number;
  maintainFiveHourWindow?: boolean;
}

export interface QuotaPoolSettings {
  enabled: boolean;
  strategy: QuotaPoolStrategy;
  members: QuotaPoolMember[];
}

export interface QuotaPoolStatus extends QuotaPoolSettings {
  activeAccountId: string | null;
}

export interface ChatFallbackSettings {
  enabled: boolean;
}

export interface CodexOAuthDeviceLogin {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export type GrokAccountSource = "external" | "managed";

export interface GrokAccount {
  accountId: string;
  email: string | null;
  authenticatedAt: number;
  isDefault: boolean;
  source: GrokAccountSource;
}

export interface GrokAccountStatus {
  authenticated: boolean;
  defaultAccountId: string | null;
  accounts: GrokAccount[];
}

export interface GrokModelCatalog {
  models: string[];
  defaultModel: string | null;
}

export type GrokLoginState = "waiting" | "complete" | "failed" | "cancelled";

export interface GrokLoginStatus {
  loginId: string;
  state: GrokLoginState;
  account: GrokAccount | null;
  error: string | null;
}

export interface CodexResetCredit {
  id: string;
  resetType: string | null;
  status: string;
  expiresAt: string | null;
  title: string | null;
  description: string | null;
}

export interface CodexResetCredits {
  availableCount: number;
  credits: CodexResetCredit[];
}

export interface CodexResetResult {
  code: string;
  windowsReset: number | null;
}

export interface ModelRoute {
  catalogId: string;
  displayName: string;
  routeId: string;
  upstreamModel: string;
  contextWindow: number | null;
  /**
   * 使用者在「模型」頁用鉛筆手動指定的最大上下文長度；null = 交回自動判定。
   *
   * 跟 `contextWindow` 分開存，畫面才說得出「這是你設的」還是「探測到的」。
   * 後端尚未回傳這個欄位之前一律 undefined，鉛筆仍可寫入，只是讀回來會是
   * 探測值。
   */
  contextWindowOverride?: number | null;
  wire: WireFormat;
  reasoning: boolean;
  streaming: boolean;
  reasoningEfforts: string[];
  defaultReasoningEffort: string | null;
  reasoningEffortTransport: ReasoningEffortTransport;
}

export type ProxyPhase =
  | "preparing"
  | "starting"
  | "running"
  | "stopping"
  | "stopped"
  | "failed";

export interface ProxyStatus {
  running: boolean;
  baseUrl: string;
  catalogPath: string | null;
  codexManaged: boolean;
  /** 上游或伺服器任務真的壞掉時的原文。來自外部，翻不了。 */
  lastError: string | null;
  /** 需要知道、但不是故障的狀態。只有代號，句子在前端組。 */
  notice: RuntimeNotice | null;
  /** Lifecycle phase. `running` remains the boolean compatibility field. */
  phase?: ProxyPhase;
  operationId?: string | null;
  generation?: number;
  stage?: string | null;
  stageElapsedMs?: number | null;
}

export interface CatalogStatus {
  proxyRunning: boolean;
  injectedModelIds: string[];
}

export interface RestoreResult {
  status: ProxyStatus;
  changed: boolean;
  cleared: string[];
  preserved: string[];
}

/** 後端要說給人聽的一句話：只有代號與參數，句子在前端組。 */
export interface RuntimeNotice {
  code: string;
  params: Record<string, string>;
}

export interface RuntimeStatus {
  proxyRunning: boolean;
  codexManaged: boolean;
  activeRequests: number;
  draining: boolean;
  restartRequired: boolean;
  restartReasons: RuntimeNotice[];
  liveApplied: RuntimeNotice[];
  activeCatalogVersion: string | null;
}

/**
 * Vellum's connection inside the running Codex Desktop. The UI acts only on
 * `restartRequired`: the bridge asks for a Codex restart before it can serve.
 */
export interface DesktopBridgeStatus {
  restartRequired: boolean;
  serving: boolean;
  bridgeState: string | null;
  bridgePid: number | null;
  officialChildPid: number | null;
  officialCodexExecutable: string | null;
  blockers: string[];
}

export interface CatalogVersion {
  id: string;
  createdAt: number;
  path: string;
}

export interface RestartResult {
  restarted: boolean;
  notice: RuntimeNotice;
}

export interface ContextBudget {
  routeId: string;
  catalogId: string;
  model: string;
  /** 命中的來源與數值 */
  source: BudgetSource;
  contextWindow: number;
  effectivePercent: number;
  effectiveWindow: number;
  /** 使用者覆寫；null = 自動 */
  overrideTokens: number | null;
  compactThresholdPercent: number;
}

export type QuotaPeriodUnit = "hour" | "day" | "week" | "month" | "unspecified";

/** 額度視窗長度。後端只給單位與數量，那句話由前端用當前語言組。 */
export interface QuotaPeriod {
  unit: QuotaPeriodUnit;
  /** 命名視窗（週／月）沒有數量 */
  amount: number | null;
}

export interface QuotaSnapshot {
  routeId: string;
  /** 已用百分比 0–100 */
  usedPercent: number;
  period: QuotaPeriod;
  resetAt: string | null;
  tier: string | null;
  /** 取自快取而非即時查詢 */
  stale: boolean;
  /** 上游 Reserve 模式提示；僅供顯示，不參與額度池選帳號。 */
  lunaReserve?: {
    active: boolean;
    usedPercent: number;
    resetAt: string | null;
  } | null;
}

export interface ContextUsage {
  usedTokens: number;
  windowTokens: number;
  turns: number;
  providerTotalTokens: number;
  /** 走勢取樣，0–1 相對值 */
  trend: number[];
  compacted: boolean;
}

/**
 * 網頁搜尋。
 *
 * Rust 端的 `SearchMode` 有四階，但介面只承認其中兩階：
 *   disabled  跟 `enabled: false` 是同一件事的兩種說法 —— UI 只給一顆開關
 *   cached    `allows_search()` 對它是 false，選了它每次搜尋都會拋錯
 * 讀寫一律走 lib/webSearch.ts，不要在畫面裡自己判斷這兩個值。
 */
export type SearchMode = "disabled" | "cached" | "indexed" | "live";

export interface SearchDomainPolicy {
  allow: string[];
  block: string[];
}

/** Brave Search 是唯一的後端；沒有其他家可選，也不會靜默退回別家。 */
export interface WebSearchSettings {
  enabled: boolean;
  mode: SearchMode;
  domainPolicy: SearchDomainPolicy;
  /**
   * 持久化的值沒有人讀 —— 引擎用的是 Codex 每次請求帶進來的
   * `search_context_size`（web_search.rs 的 response_length_default）。
   * 保留欄位只為了往返時不掉值，**不要曝到畫面上**。
   */
  searchContextSize: string;
}

/** 金鑰不隨設定往返，後端只回「有沒有」。 */
export interface WebSearchSettingsView {
  settings: WebSearchSettings;
  hasBraveApiKey: boolean;
  /** 只有剛完成「舊後端設定沒有金鑰所以關掉搜尋」的遷移時才有值，讀一次就沒了。 */
  migrationNotice?: RuntimeNotice | null;
}

export interface WebSearchProbeResult {
  output: string;
  resultCount: number;
}

/**
 * 一個 Codex 工作階段。
 *
 * 身分來自 history.rs 的 `conversation_key`（Codex 送的 conversation_id／thread_id
 * 的 SHA256）。那是雜湊，**對人沒有意義** —— 所以畫面靠「模型 + 用量 + 最後活動」
 * 讓人分辨，短碼只當備用識別。
 *
 * `label` 留給後端有辦法拿到工作目錄／專案名時用；拿不到就是 null，
 * 畫面不會自己編一個名字出來。
 */
export interface SessionStatus {
  /** conversation_key（雜湊）。UI 只顯示前幾碼。 */
  id: string;
  /** 人看得懂的名字（工作目錄／專案）。拿不到就 null。 */
  label: string | null;
  routeId: string;
  provider: string;
  model: string;
  usedTokens: number;
  windowTokens: number;
  /** 壓縮門檻百分比，跟 ContextBudget 同一個來源 */
  compactThresholdPercent: number;
  /** epoch 秒。判斷「還連著嗎」唯一的依據。 */
  lastActivityAt: number;
}

export interface ProbeResult {
  reachable: boolean;
  wire: WireFormat | null;
  models: string[];
  contextWindow: number | null;
  streaming: boolean;
  reasoning: boolean;
  serverSideResume: boolean;
  modelCapabilities: ModelCapability[];
  /** 探不到、需要人填的欄位名 */
  needsInput: string[];
}

export interface ModelProbeError {
  model: string;
  message: string;
  stage?: string;
  outcome?: string;
  status?: number;
  timeout?: boolean;
  retryAfter?: number;
}

/**
 * Provider 級重新探測（`reprobeRouteCapabilities`）的結果。不是成敗二選一：
 * 刷新 `/models` 型錄跟驗證已選模型是兩件事，一個已選模型探測失敗不代表
 * 整輪重新探測「失敗」——其他已選模型可能都成功了。只有型錄刷新本身連不上
 * 或憑證錯誤，指令才會整個回錯。
 */
export interface RouteReprobeReport {
  /** 這次刷新型錄找到的模型數。 */
  discovered: number;
  /** 這次實際嘗試驗證的模型數（= 已選模型 ∩ 型錄裡還在的模型）。 */
  targeted: number;
  succeeded: number;
  failed: number;
  /** 已選但型錄裡已經沒有的模型數——跟 `failed`（探測跑了但沒過）不同。 */
  skipped: number;
  errors: ModelProbeError[];
}

export interface HistoryStorageTelemetry {
  logicalLiveBytes: number;
  mainDbPhysicalBytes: number;
  walBytes: number;
  compactionJournalBytes: number;
  historyTruncatedWithoutCompaction: number;
  historyTruncatedItems: number;
  lastMaintenanceAt: number | null;
  lastVacuumAt: number | null;
  lastJournalRetentionDeleted: number;
}

export interface Health {
  pooled: boolean;
  connections: number;
  firstByteMs: number | null;
  reasoningVisible: boolean;
  historyRetentionDays: number;
  historyStorage?: HistoryStorageTelemetry | null;
}

export interface Overview {
  route: Route | null;
  lastSuccessfulRoute: RouteTelemetry | null;
  quota: QuotaSnapshot | null;
  usage: ContextUsage;
  health: Health;
}

export interface RouteTelemetry {
  routeId: string;
  provider: string;
  model: string;
  createdAt: number;
}

export interface ProviderModelStatus {
  catalogId: string;
  displayName: string;
  upstreamModel: string;
  contextWindow: number | null;
  effectiveWindow: number;
  reasoning: boolean;
  streaming: boolean;
}

export interface ProviderOverview {
  route: Route;
  appliedToRunningProxy: boolean;
  quota: QuotaSnapshot | null;
  quotaWindows: QuotaSnapshot[];
  quotaError: string | null;
  models: ProviderModelStatus[];
  latestInputTokens: number;
  turns: number;
  firstByteMs: number | null;
}

export interface RequestLogEntry {
  id: number;
  routeId: string;
  /** 目前的顯示名稱，讀取時用 routeId 換算，不是紀錄當下存的那個 */
  provider: string;
  model: string;
  inputTokens: number;
  outputTokens: number;
  cachedInputTokens?: number;
  status: number;
  error: string | null;
  errorCategory?: string | null;
  retryAfter?: number | null;
  durationMs: number;
  firstByteMs: number | null;
  createdAt: number;
  connectionId?: string | null;
  /** 串流品質分類；與 transport outcome 分開顯示 */
  streamQuality?: string | null;
  firstOutputDeltaMs?: number | null;
  firstReasoningDeltaMs?: number | null;
  outputDeltaCount?: number;
  reasoningDeltaCount?: number;
  /** Stable short SHA-256 identity of the Vellum request id; lets the Log
      screen correlate a parent request row to its spawned sub-agent runs
      without exposing the raw request id. */
  requestIdHash?: string | null;
  controlAccountHash?: string | null;
  executionAccountHash?: string | null;
  /** Why Vellum itself sent this request, such as "chat_fallback". */
  reviewReason?: string | null;
}

export interface CompactionLogEntry {
  id: number;
  createdAt: number;
  engine: string;
  outcome: string;
  reason?: string | null;
  tokensBefore?: number | null;
  tokensAfter?: number | null;
  sourceModelVisibleTokens?: number | null;
  replacementModelVisibleTokens?: number | null;
  replacementDurableTokens?: number | null;
  qualityOutcome?: string | null;
  candidateGeneration?: number | null;
  fallbackReason?: string | null;
  itemsBefore?: number | null;
  itemsAfter?: number | null;
  window?: number | null;
  activeTokens?: number | null;
  thresholdPercent?: number | null;
  /** Absent for a stateless standalone compact that was never journaled —
      not a loading state, an honest "no durable checkpoint exists". */
  checkpointId?: string | null;
  generation?: number | null;
}

export interface SubagentLogEntry {
  id: number;
  createdAt: number;
  kind: string;
  callId?: string | null;
  parentRequestId?: string | null;
  childRequestId?: string | null;
  childModel?: string | null;
  linkMethod?: string | null;
  linkConfidence?: string | null;
}

/**
 * 一個 subagent run 的真實狀態機。`completed` 只在被 join 的 child 請求
 * 自己的 usage/outcome 說成功時才成立 —— 不是看到 SpawnCompleted 事件
 * 就代表成功；那只證明 parent 收到了「一個」工具結果。
 */
export type SubagentRunState =
  | "requested"
  | "running"
  | "completed"
  | "failed"
  | "cancelled"
  | "ambiguous"
  | "unlinked";

export type SubagentLinkConfidence = "exact" | "heuristic" | "unlinked";

export interface SubagentRun {
  callId?: string | null;
  state: SubagentRunState;
  /** Stable short SHA-256 identities; the raw request ids never reach the UI. */
  parentRequestHash?: string | null;
  childRequestHash?: string | null;
  /** `request_usage.id` navigation anchors: scroll to the parent/child row. */
  parentUsageEntryId?: number | null;
  childUsageEntryId?: number | null;
  routeId?: string | null;
  model?: string | null;
  effort?: string | null;
  linkConfidence: SubagentLinkConfidence;
  requestedAt: number;
  completedAt?: number | null;
  durationMs?: number | null;
  outcome?: string | null;
  errorCategory?: string | null;
}

export interface ProviderUsage {
  provider: string;
  requests: number;
  inputTokens: number;
  outputTokens: number;
  failedRequests: number;
}

export interface RequestLogRouteOption {
  routeId: string;
  provider: string;
}

export interface RequestLog {
  entries: RequestLogEntry[];
  providers: ProviderUsage[];
  /** Matching rows, not the current page length. */
  entryTotal?: number;
  entryOffset?: number;
  compactionTotal?: number;
  subagentTotal?: number;
  entryRoutes?: RequestLogRouteOption[];
  compactionEvents?: CompactionLogEntry[];
  /** 原始逐事件 feed，保留供除錯用；畫面改看 subagentRuns。 */
  subagentEvents?: SubagentLogEntry[];
  subagentRuns?: SubagentRun[];
}

export interface BootTelemetry {
  bootCount: number;
  startedAt: number;
  previousStartedAt: number | null;
  pid: number;
}

export interface UsageActivityDay {
  date: string;
  /** 當天全部：輸入（含快取）加輸出。 */
  tokens: number;
  /** 以下兩項只涵蓋 Vellum 自己記錄的請求。 */
  outputTokens: number;
  /** 輸入裡讀寫快取的部分；當天有請求沒記到這一項時是 null，不是 0。 */
  cacheTokens: number | null;
  /** tokens 裡來自 Codex 個人檔案的部分，上游只給一個總數。 */
  profileTokens: number;
  requests: number;
}

export interface UsageProviderTotal {
  routeId: string;
  provider: string;
  tokens: number;
  accountCount: number;
  source: "codex_profile" | "proxy";
}

export interface UsageActivity {
  days: UsageActivityDay[];
  totalTokens: number;
  peakTokens: number;
  longestTaskDurationMs: number;
  currentStreakDays: number;
  longestStreakDays: number;
  providers: UsageProviderTotal[];
  officialSource: "codex_profile" | "proxy_fallback";
  warning: RuntimeNotice | null;
}

/** 熱區圖的一格：某一天的用量。 */
export interface UsageDay {
  /** ISO 日期 YYYY-MM-DD（本地時區） */
  date: string;
  inputTokens: number;
  outputTokens: number;
  requests: number;
  failedRequests: number;
  /** inputTokens 裡讀寫快取的部分；null 是沒有記到。 */
  cacheTokens?: number | null;
  /** inputTokens 裡只有總數、分不出輸入輸出的部分。 */
  profileTokens?: number;
}

/**
 * 每日／每週／累計用量。
 *
 * 熱區圖需要的是「連續的日曆」，不是「有紀錄的那幾天」—— 沒有用量的日子
 * 也要是一格空格，不然看不出斷點。所以 days 必須是補滿的連續區間。
 */
export interface UsageHeatmap {
  days: UsageDay[];
  /** 累計（不受 days 區間限制） */
  totalInputTokens: number;
  totalOutputTokens: number;
  totalRequests: number;
  /** 單日最大值，用來正規化色階；後端算好，前端不要自己掃 */
  maxDayTokens: number;
}

export type UpdateComponent = "desktop";
export type UpdateChannel = "stable" | "preview";
export type UpdatePhase =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "verifying"
  | "staged"
  | "waitingForIdle"
  | "waitingForRestart"
  | "applying"
  | "validating"
  | "applied"
  | "blocked"
  | "failed"
  | "rolledBack";
export type UpdateAttention = "none" | "available" | "waitingIdle" | "waitingRestart" | "failed";

export interface LayerStatus {
  component: UpdateComponent;
  currentVersion: string;
  availableVersion: string | null;
  stagedVersion: string | null;
  channel: UpdateChannel;
  phase: UpdatePhase;
  applyCondition: string;
  releaseNotes: string | null;
  failureReason: string | null;
  operationId: string | null;
  targetVersion: string | null;
  downloadBytes: number;
  downloadTotal: number;
  liveAutoUpdate: boolean;
}

export interface UpdatePreferences {
  channel: UpdateChannel;
  autoCheck: boolean;
  autoDownload: boolean;
}

export interface UpdateStatusSnapshot {
  desktop: LayerStatus;
  preferences: UpdatePreferences;
  liveAutoUpdate: boolean;
  attention: UpdateAttention;
  /** Unix seconds of the last check that reached GitHub. */
  checkedAt: number | null;
  /** A Desktop restart waiting for running work to finish. */
  restartSchedule: RestartSchedule | null;
}

export interface RestartSchedule {
  version: string | null;
  openTurns: number;
  activeRequests: number;
  since: number;
}

export type RestartToUpdate = "restarting" | "scheduled";

export interface UpdateOperation {
  operationId: string;
  component: UpdateComponent;
  phase: UpdatePhase;
  targetVersion: string | null;
}
