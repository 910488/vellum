import type { ResourceTree } from "../resources";

const zhTW: ResourceTree = {
  "requestErrors": {"quota": "額度用完或請求被限流。", "auth": "登入驗證遭拒，請重新登入。", "cancelled": "請求已取消或連線已關閉。", "protocol": "無法讀取上游回應。", "rejected": "請求被上游拒絕。", "unavailable": "上游服務暫時故障。", "other": "請求失敗，請查看技術資料。", "retryAfter": "至少等待 {{time}} 後再重試。", "retries": "已重試 {{count}} 次。", "reasons": {"unsupported": "含有不支援的請求選項。", "tools": "工具定義不符合要求的格式。", "continuation": "找不到上一筆回應。", "context": "對話超過上下文限制。", "policy": "內容遭上游政策拒絕。"}},
  "quotaActions": {"resetCount": "重置次數：{{count}}", "resetHint": "展開可用的重置券；查看清單不會消耗券。", "fiveHourHint": "切換 5 小時窗自動管理；不會立即消耗重置券。"},
  "tabPolish": {
    "details": "詳細資料",
    "loginExpired": "登入已失效，請重新登入。",
    "rateLimited": "Grok 暫時限流（429），稍後會自動重試。",
    "genericError": "操作未完成，請查看詳細資料後重試。",
    "settingsTitle": "設定",
    "settingsIndex": "設定分類",
    "groups": {
      "general": "一般與顯示",
      "network": "連線與網路",
      "diagnostics": "診斷與復原"
    },
    "logLead": "查看用量趨勢、請求結果與執行紀錄。",
    "time": {
      "hoursMinutes": "{{hours}} 小時 {{minutes}} 分",
      "minutesSeconds": "{{minutes}} 分 {{seconds}} 秒",
      "seconds": "{{seconds}} 秒"
    },
    "headers": {
      "time": "時間",
      "model": "供應商／模型",
      "tokens": "輸入 → 輸出",
      "cache": "快取",
      "duration": "耗時",
      "status": "結果"
    },
    "moreActions": "更多帳號操作",
    "fiveHourOn": "5 小時窗自動重置：開",
    "fiveHourOff": "5 小時窗自動重置：關",
    "domainRules": "{{count}} 條網域存取規則",
    "allowed": "允許：{{domains}}",
    "blocked": "封鎖：{{domains}}",
    "anyDomain": "所有網域",
    "noBlocked": "無",
    "technical": "技術資料",
  },
  "common": { "expiresAt": "到期時間：{{month}}月{{day}}日 {{time}}（{{zone}}）", "expiredAlready": "已過期", "expiresInMinutes": "剩 {{value}} 分鐘", "expiresInHours": "剩 {{value}} 小時", "expiresInDays": "剩 {{value}} 天","emDash": "—", "none": "—", "listSeparator": "；", "itemSeparator": "、", "loading": "讀取中…", "processing": "處理中…", "refreshing": "更新中…", "refresh": "重新整理", "save": "儲存", "cancel": "取消", "close": "關閉", "remove": "移除", "enabled": "啟用", "disabled": "停用", "yes": "是", "no": "否", "provider": "Provider", "model": "模型", "justNow": "剛剛", "minutesAgo": "{{count}} 分鐘前", "hoursAgo": "{{count}} 小時前", "daysAgo": "{{count}} 天前", "resetAt": "{{month}}月{{day}}日 {{time}} 重設", "previousPage": "上一頁", "nextPage": "下一頁", "pageOf": "第 {{page}} / {{total}} 頁", "shortcutTitle": "{{label}}（Ctrl+{{n}}）", "statusUpdateFailed": "狀態更新失敗：{{detail}}", "visible": "顯示", "hidden": "隱藏", "totalItems_one": "共 {{count}} 筆", "totalItems_other": "共 {{count}} 筆", "itemsNeedAttention_one": "個項目需要處理", "itemsNeedAttention_other": "個項目需要處理", "notice": {"info": "提示", "warn": "注意", "error": "失敗"},},
  "navigation": {
    "mainAria": "主導覽",
    "today": {
      "label": "現況",
      "title": "現況",
      "blurb": "Proxy、Provider 與額度狀態"
    },
    "models": {
      "label": "模型",
      "title": "模型",
      "blurb": "Provider 與 Codex 模型選單"
    },
    "log": {
      "label": "紀錄",
      "title": "紀錄",
      "blurb": "Token 統計與請求紀錄"
    },
    "updates": {
      "label": "更新",
      "blurb": "檢查、下載與安裝更新"
    },
    "settings": {
      "label": "設定",
      "title": "設定",
      "blurb": "顯示、網路與診斷設定"
    }
  },
  "status": {
    "live": "生效中",
    "pending": "待生效",
    "off": "已停用",
    "reading": "讀取中…",
    "proxyStopped": "Proxy 未啟動",
    "codexNotManaged": "Codex 未導向 Vellum",
    "lastSuccessfulRequest": "最近成功請求",
    "defaultRoute": "預設路由",
    "noProviderYet": "還沒有 Provider",
    "quotaRemaining": "額度剩 {{percent}}%",
    "restartCodexRequired": "需重新啟動 Codex",
    "restartReasonBridge": "Codex 與 Vellum 的連線需要重新啟動 Codex 才會恢復",
    "updateAvailable": "更新可用",
    "updateWaitingRestart": "已下載，下次啟動套用",
    "updateFailed": "更新失敗或已還原",
    "remedy": {
      "startProxy": "啟動 Proxy 後生效",
      "restartProxy": "重新啟動 Proxy 後生效",
      "restartCodex": "重新啟動 Codex 後會出現在模型選單"
    }
  },
  "vocabulary": {
    "quotaUnavailable": "這個端點不提供額度查詢",
    "source": {
      "override": "你手動設定的值",
      "modelCache": "Provider 的模型快取",
      "catalog": "Codex 模型選單",
      "fallback": "備援值"
    }
  },
  "quota": {
    "lunaReserve": "Luna Reserve",
    "period": {
      "week": "週額度",
      "month": "月額度",
      "hours_one": "{{count}} 小時額度",
      "hours_other": "{{count}} 小時額度",
      "days_one": "{{count}} 天額度",
      "days_other": "{{count}} 天額度",
      "unspecified": "使用額度"
    },
    "remainingLabel": "{{period}}剩餘 {{remaining}}%"
  },
  "heatmap": {
    "tokens": "{{value}} 個 token",
    "gridAria": "token 用量熱區圖 · {{mode}}",
    "mode": {
      "daily": "每日",
      "weekly": "每週",
      "cumulative": "累計"
    },
    "monthLabel": "{{month}}月",
    "aria": "使用量熱區圖",
  },
  "runtime": {"notice": {"codexConfigStillPointedAtVellum": "Codex 的設定仍指向 Vellum。啟動 Proxy 後重新啟動 Codex App 即可接續使用。", "codexRunning": "Codex 正在執行；請重新啟動以載入 Proxy 與模型選單", "proxyStoppedCodexRestartRequired": "Proxy 已停止並還原設定；請重新啟動 Codex 以離開舊的 Proxy／Bridge 連線", "codexRestartDetected": "已偵測到 Codex 重新啟動；Proxy 與模型選單已載入", "routesAndCatalogUpdated": "Provider 設定與模型選單已變更；重新啟動 Vellum Proxy 與 Codex 後生效", "catalogRestored": "已還原模型選單；Codex 需要重新啟動", "catalogUpdated": "模型選單已更新", "enhancedBridgeLost": "Codex 與 Vellum 的連線中斷，目前無法送出訊息。重新啟動 Codex 就會恢復。", "enhancedDesktopRuntimeChanged": "Codex 的連線設定已變更；請重新啟動 Codex 以套用", "enhancedLaunchCoreRepaired": "Codex Desktop 已更新核心，Vellum 已自動重新啟動 Proxy 並備妥新的啟動設定；請重新啟動 Codex（先前啟動：{{launchId}}）", "enhancedLaunchCoreRepairFailed": "Codex Desktop 更新後，Vellum 無法自動重新啟動 Proxy：{{reason}}。請手動重新啟動 Proxy，再重新啟動 Codex。", "officialAccountSwitchNativePlane": "Vellum 的帳號切換不會改變 Codex Desktop 本身登入的帳號", "enhancedDesktopBridgeReady": "Codex 已重新啟動，並已連上 Vellum（啟動 {{launchId}}）", "enhancedDesktopBridgeFailed": "Codex 已重新啟動，但沒有連上 Vellum：{{reason}}", "enhancedDesktopRuntimeNotArmed": "Proxy 已啟動，但沒有準備好 Codex 與 Vellum 的連線。原因：{{detail}}", "enhancedDesktopBridgeNotObserved": "Codex 已重新開啟，但還沒有連上 Vellum（啟動 {{launchId}}）", "routeHotSwapped": "路由已即時切換", "slotSwitched": "{{slot}} 已切換至 {{model}}", "restartSucceeded": "Codex 已安全重新啟動；新的執行階段設定已載入", "restartNotDetected": "已送出啟動 Codex 的要求，但 5 秒內沒有偵測到 App；請手動開啟", "restartProcessCloseTimedOut": "Codex 未在 {{seconds}} 秒內完全關閉；已取消重新啟動。選擇「仍要重新啟動」會強制結束 Codex，可能遺失尚未寫入磁碟的內容。", "restartProcessStillRunning": "Codex 尚未完全結束（結束代碼 {{exitCode}}）；已取消重新啟動。選擇「仍要重新啟動」會強制結束 Codex，可能遺失尚未寫入磁碟的內容。", "restartBlockedByActiveRequests_one": "仍有 {{count}} 個請求執行中", "restartBlockedByActiveRequests_other": "仍有 {{count}} 個請求執行中", "restartBlockedByCodexTurn_one": "Codex Desktop 有 {{count}} 個對話正在進行；現在重新啟動會遺失它還沒寫入磁碟的內容", "restartBlockedByCodexTurn_other": "Codex Desktop 有 {{count}} 個對話正在進行；現在重新啟動會遺失它們還沒寫入磁碟的內容", "restartBlockedByLifecycle": "Proxy 正在啟動、停止或變更設定，請稍後再試", "restartTimedOut": "重新啟動在 3 分鐘內沒有完成，已放棄；已恢復接受新請求", "restartExecutableMissing": "找不到可驗證的 Codex App 執行檔", "restartExecutableInvalid": "Codex App 執行檔不存在或不是絕對路徑", "restartUnavailableInPreview": "瀏覽器預覽不會重新啟動 Codex", "usageOAuthNotConfigured": "Vellum 尚未設定 OpenAI OAuth；OpenAI 的用量暫以 Proxy 紀錄推估", "usageProfileUnavailable_one": "{{count}} 個 OpenAI OAuth 帳號的 Codex Token 統計暫時無法讀取", "usageProfileUnavailable_other": "{{count}} 個 OpenAI OAuth 帳號的 Codex Token 統計暫時無法讀取", "webSearchDisabledMissingBraveKey": "由於尚未設定 Brave Search API 金鑰，第三方網頁搜尋已被停用。請在設定中新增金鑰以重新啟用。"},},
  "settings": {
    "language": {
      "title": "語言",
      "blurb": "選擇介面語言。選「跟隨系統」會依作業系統語言自動判定。",
      "option": {
        "system": "跟隨系統",
        "zh-TW": "繁體中文",
        "zh-CN": "简体中文",
        "en": "English",
        "ja": "日本語"
      },
    },
    "theme": {
      "title": "外觀",
      "blurb": "淺色或深色。選「跟隨系統」會照 Windows／macOS 的設定。",
      "option": {
        "system": "跟隨系統",
        "light": "淺色",
        "dark": "深色"
      }
    },
    "page": { "saved": "設定已儲存",
      "webSearch": { "title": "網頁搜尋", "toggle": "啟用第三方 Provider 網頁搜尋", "description": "啟用後，非官方 Provider 可使用 Codex 網頁搜尋工具，查詢由 Brave Search 處理。停用時，Vellum 會在轉送請求前移除搜尋工具。OpenAI 官方 Provider 使用原生搜尋服務，不受此設定影響。", "braveKey": "Brave Search API 金鑰", "braveKeySaved": "已設定；輸入新金鑰即可更新", "braveKeyPlaceholder": "輸入 Brave Search API 金鑰", "braveKeyHint": "API 金鑰會以加密形式儲存於本機，不寫入一般設定檔，亦不會提供給模型。", "reach": "網頁存取範圍", "reachOption": { "indexed": "僅使用索引結果", "live": "允許擷取公開網頁" }, "reachHint": { "indexed": "模型僅接收搜尋後端回傳的標題與摘要，不擷取原始網頁內容。", "live": "模型可擷取搜尋結果中的公開 HTTP(S) 網頁；本機、私有網路及雲端中繼資料位址均會封鎖。" }, "probe": "搜尋連線測試", "probeAction": "執行測試", "probing": "正在測試…", "probeHint": "送出最小查詢以驗證 Brave Search 的連線與回應狀態。", "probeOk": "Brave Search 已回傳 {{count}} 筆結果", "probeEmpty": "Brave Search 連線正常，但未回傳搜尋結果", "probedAt": "{{when}}完成測試", "needsBraveKey": "網頁搜尋已啟用，但尚未設定 Brave Search API 金鑰；新增金鑰前查詢會一直失敗。", "domainAllow": "允許清單", "domainBlock": "封鎖清單", "domainHint": "每行輸入一個網域。兩份清單皆為空時不限制網域；設定允許清單後，搜尋結果僅保留清單內的網域。" },
      "dashboard": { "title": "儀表板 Provider 顯示設定", "note": "已選擇 {{count}} 個 Provider。此設定僅控制現況頁的顯示內容，不會變更 Provider 的啟用狀態。", "disabledVisible": "顯示（已停用）" },
      "restore": { "title": "還原 Codex 原始設定", "description": "移除 Vellum 的 Proxy 位址、boundary key 與模型選單項目，並還原原本的預設 Provider。為了讓既有 Vellum 對話仍可由原生 Codex 開啟，會保留一個不經 Proxy、直接連到 OpenAI 的相容 Provider。登入憑證、聊天紀錄、專案分組及工作區資料均予以保留。", "action": "還原 Codex 原始設定", "cleared": "設定已還原", "result": "執行結果", "nothingToClear": "未偵測到需要移除的 Vellum 設定", "preserved": "保留項目：{{items}}。" },
      "updates": {"simple": {"versionLabel": "目前版本 Vellum {{version}}", "state": {"current": "已是最新版本", "currentChecked": "已是最新版本 · 上次檢查 {{time}}", "checking": "正在檢查更新…", "downloading": "正在背景下載 · {{percent}}%", "ready": "已下載完成。關閉 Vellum 時會自動安裝，也可以現在就重新啟動。", "scheduled": "已排定：{{work}}結束後，Vellum 會自動重新啟動並更新。", "failed": "更新沒有完成：{{reason}}", "unsigned": "這個版本沒有更新簽章，無法自動更新。請手動安裝一次新版，之後就會自動更新。", "available": "有新版本可以更新。", "scheduledSoon": "已排定：進行中的工作都結束了，Vellum 即將重新啟動並更新。", "installing": "正在安裝…", "updated": "已更新到 {{version}}。",}, "busy": {"turns_one": "{{count}} 段 Codex 對話", "turns_other": "{{count}} 段 Codex 對話", "requests_one": "{{count}} 個請求", "requests_other": "{{count}} 個請求", "and": "與 "}, "action": {"check": "檢查更新", "checking": "檢查中…", "cancel": "取消下載", "restart": "立即重新啟動並更新", "unschedule": "取消排定", "retry": "重試", "downloads": "開啟下載頁", "notes": "版本說明", "update": "下載並更新", "restarting": "正在重新啟動…", "repair": "用快取安裝檔修復"}, "auto": "自動更新", "autoHint": "在背景下載新版，關閉 Vellum 時安裝。不會中斷進行中的對話。", "early": "搶先體驗版", "earlyHint": "每日組建，比正式版早拿到修正，也可能不穩定。", "notesTitle": "版本說明", "downloadBytes": "{{downloaded}} MB / {{total}} MB"}, "title": "軟體更新", "actionFailed": "更新操作失敗：{{error}}", "reason": {"githubRateLimited": "GitHub 暫時限制了查詢次數，稍後會自動再試。", "unknown": "原因不明，請稍後再試。", "proxyBusy": "Proxy 還有請求在處理中，請等它完成後再試。", "coreBusy": "Codex 還有任務在執行，請等它完成後再試。", "nothingStaged": "沒有已下載、可安裝的更新。", "desktopInstallDidNotComplete": "安裝程式沒有完成，Vellum 仍是舊版本。請重新下載後再試。", "intelMacUnsupported": "尚未支援 Intel Mac。", "missingAsset": "此版本沒有適用於這個平台的安裝檔。", "desktopInstallIncomplete": "更新沒有完整套用：安裝的檔案缺少或與這個版本不符。請用快取的安裝檔重新安裝；會先等待進行中的對話結束。"},},
      "advanced": { "title": "重新啟動與模型選單", "activeRequests": "執行中的請求", "drainTitle": "暫停接收新請求", "draining": "已暫停接收新請求，正在等待執行中的請求完成", "accepting": "目前正常接收請求", "drainHint": "執行中的請求不會中斷。暫停後，Vellum 將拒絕所有新請求，直到手動恢復接收。", "resume": "恢復接收新請求", "stop": "暫停接收新請求", "catalogVersion": "目前模型選單版本", "notCreated": "尚未建立", "restartTitle": "重新啟動 Codex", "restartHint": "等待執行中的請求安全完成後，重新啟動 Codex。", "restartAction": "重新啟動 Codex", "restarting": "正在等待進行中的請求、關閉 Codex，再等它重新連上 Vellum（最多 90 秒）…", "restartingAction": "正在重新啟動…", "restartAnyway": "仍要重新啟動", "catalogHistory": "模型選單版本紀錄", "rollback": "還原", "noVersions": "目前沒有可供還原的模型選單版本。每次更新模型選單時，系統會自動建立版本紀錄。", "restartRequired": "重新啟動後生效", "applied": "最近的狀態" },
      "logs": { "title": "診斷紀錄", "description": "將 Vellum 與 Proxy 保留的文字紀錄匯出成 ZIP。匯出時會再次遮蔽金鑰、Token 與使用者路徑；不包含憑證、設定、聊天紀錄或資料庫。", "export": "匯出全部紀錄 ZIP", "exporting": "正在匯出…", "exported": "已匯出至 {{path}}", "hint": "ZIP 會儲存到下載資料夾，並附上檔案清單與截短紀錄。" },
      "app": { "title": "應用程式控制", "exit": "結束 Vellum", "exitHint": "結束 Vellum 時將停止 Proxy 並還原 Codex 原始連線設定；聊天紀錄與專案資料不受影響。" },
      "errors": { "partialRefresh": "部分資料更新失敗：{{detail}}", "restore": "還原失敗：{{detail}}", "drain": "無法更新是否接收新請求：{{detail}}", "restart": "無法重新啟動 Codex：{{detail}}", "rollback": "無法還原模型選單：{{detail}}", "webSearchSave": "無法儲存網頁搜尋設定：{{detail}}", "logExport": "無法匯出診斷紀錄：{{detail}}" }
    }
  },
  "today": {
    "title": "現況",
    "loading": "正在讀取狀態…",
    "noSuccessfulRequest": "還沒有成功的請求",
    "addProvider": "加入 Provider",
    "providerTokens": "當前 Provider 累計 Token",
    "requests_one": "{{count}} 次請求",
    "requests_other": "{{count}} 次請求",
    "lastActivity": "最後活動",
    "proxy": {
      "start": "啟動 Proxy",
      "stopRestore": "停止 Proxy 並還原 Codex"
    },
    "quota": {
      "tightest": "週額度剩最少的 Provider",
      "remaining": "額度剩餘",
      "noData": "目前沒有 Provider 回報額度"
    },
    "context": {
      "nearestThreshold": "最接近壓縮門檻的工作階段",
      "usage": "上下文用量",
      "threshold": "壓縮門檻 {{percent}}%",
      "compactThreshold": "壓縮門檻",
      "averageTurn": "平均每輪",
      "atRate": "以這個速度",
      "trend": "上下文用量走勢"
    },
    "sessions": {
      "title": "工作階段",
      "count": "{{live}} 個活動中 / 共 {{total}} 個",
      "rest": "其餘的工作階段",
      "untitled": "未命名工作階段"
    },
    "providers": {
      "title": "Provider 狀態",
      "noModels": "沒有可用模型",
      "quotaFailed": "額度查詢失敗",
      "notQueried": "還沒查過",
      "lastChecked": "{{since}}查詢",
      "refreshTitle": "重新查詢 {{provider}} 的額度",
      "querying": "查詢中…",
      "refresh": "重新查詢",
      "empty": "沒有要顯示的 Provider。到「設定」勾選，或到「模型」新增一家。"
    },
    "health": {
      "title": "連線品質",
      "connectionReuse": "連線復用",
      "reusing_one": "復用中 · {{count}} 條連線",
      "reusing_other": "復用中 · {{count}} 條連線",
      "notReusing": "未復用",
      "firstByte": "首字延遲",
      "reasoning": "推理內容",
      "history": "歷史保存",
      "historyValue_one": "{{days}} 天 · 已加密",
      "historyValue_other": "{{days}} 天 · 已加密"
    },
    "headroom": {
      "exceeded": "已超過門檻，下個對話回合將觸發壓縮",
      "noEstimate": "尚無對話回合可供估算",
      "estimate_one": "預估還可進行 {{count}} 個對話回合",
      "estimate_other": "預估還可進行 {{count}} 個對話回合"
    },
    "errors": {
      "partialRefresh": "部分資料更新失敗：{{detail}}",
      "quotaRefresh": "額度查詢失敗：{{detail}}",
      "proxyOperation": "Proxy 操作失敗：{{detail}}"
    }
  },
  "models": {
    "title": "模型",
    "ui": {
      "catalogTitle": "設定 Codex 模型選單", "catalogHint": "先連線帳號或 Provider，再挑出要送進 Codex 模型選單的模型。", "wireUnknown": "無法自動判定，請選擇", "customProvider": "自訂 Provider", "errors": { "partialRefresh": "部分資料更新失敗：{{detail}}", "noReset": "目前沒有可用的 Reset。", "resetSuccess": "OpenAI 額度已重設。", "resetCompleted": "Reset 已完成（{{code}}）。", "resetFailed": "Reset 失敗：{{detail}}", "resetLookupFailed": "Reset 查詢失敗：{{detail}}", "oauthExpired": "授權碼已過期，請重新登入。", "oauthLoginFailed": "ChatGPT 登入失敗：{{detail}}", "oauthSwitchFailed": "無法切換 ChatGPT 帳號：{{detail}}", "oauthRemoveFailed": "無法移除 ChatGPT 帳號：{{detail}}", "oauthRefreshFailed": "無法更新 ChatGPT 登入：{{detail}}", "oauthLogoutFailed": "無法登出 ChatGPT：{{detail}}", "probeFailed": "無法偵測這個端點：{{detail}}", "opencodeApiKeyRequired": "請輸入 OpenCode Zen API key。", "opencodeConnectFailed": "無法連線 OpenCode Zen：{{detail}}", "modelProbeFailed": "無法驗證 {{model}}：{{detail}}", "modelToolProbeFailed": "{{model}} 未回傳 Codex 可用的結構化工具呼叫。", "routeRefreshFailed": "無法更新 Provider 狀態：{{detail}}", "reprobeFailed": "重新偵測能力失敗：{{detail}}", "routeRemoveFailed": "無法移除 Provider：{{detail}}", "providerModelRequired": "每個 Provider 至少要保留一個模型。", "catalogRefreshFailed": "無法更新 Codex 模型選單：{{detail}}", "wireRequired": "無法自動判定 API 協定，請選擇 Responses API 或 Chat Completions。", "modelRequired": "偵測不到模型名稱，請手動填寫。", "routeAddFailed": "無法加入 Provider：{{detail}}", "grokLoginFailed": "Grok 登入失敗：{{detail}}", "grokStartFailed": "無法啟動 Grok 登入：{{detail}}", "grokCancelFailed": "無法取消 Grok 登入：{{detail}}", "grokSwitchFailed": "無法切換 Grok 帳號：{{detail}}", "grokRefreshFailed": "無法更新 Grok 帳號：{{detail}}", "grokRemoveFailed": "無法移除 Grok 帳號：{{detail}}", "detectAttention": "需補充", "detectFact": "已偵測" },
      "confirm": {
        "removeAccount": { "title": "移除 ChatGPT 帳號", "confirmLabel": "移除帳號", "factAccount": "帳號", "factEffect": "影響", "effectValue": "Vellum 會忘記這個帳號的登入憑證；要再用它得重新登入。" },
        "logoutAll": { "title": "登出所有 ChatGPT 帳號", "confirmLabel": "全部登出", "factAccount": "帳號", "factEffect": "影響", "accountsValue": "所有已連接的 ChatGPT 帳號", "effectValue": "每個帳號都會從 Vellum 移除，之後都要重新登入。" },
        "removeGrokAccount": { "title": "移除 Grok 帳號", "confirmLabel": "移除帳號", "factAccount": "帳號", "factEffect": "影響", "effectValue": "Vellum 會忘記這個帳號的登入憑證；要再用它得重新登入。" },
        "removeRoute": { "title": "移除 Provider", "confirmLabel": "移除 Provider", "factProvider": "Provider", "factEffect": "影響", "effectValue": "這個 Provider 與它整份模型選單都會被移除；要復原得重新加入一次。" },
        "consumeReset": { "title": "使用一個 Reset", "confirmLabel": "使用 Reset", "factAccount": "帳號", "factEffect": "影響", "effectValue": "這會消耗一筆 Reset 額度，且無法復原。" }
      },
      "chatgpt": { "title": "ChatGPT 帳號", "description": "設定官方模型使用的帳號。已送出的請求使用原帳號；切換成功後建立的新請求使用新帳號。Token 通常會自動更新，不需要重新登入。" },
      "pool": { "strategyLabel": "分配策略", "strategyRank": "依順位", "strategyBalanced": "智慧平衡", "balancedHint": "以數小時為尺度修正累積用量差距，兼顧週與 5 小時上限；快取熱的對話優先留在原帳號，只有平衡收益大於重送成本，或快取轉冷且值得移動時才換帳號。", "lastSelected": "最近選取：{{account}}。不同對話可能同時使用不同帳號。", "selectedLast": "最近選取", "title": "額度池", "onHint": "池裡的帳號自動接手；每個帳號可以保留一段每週額度。", "offHint": "關閉時維持手動切換，新請求使用你選定的帳號。", "rules": "判定規則", "rulesTitle": "額度池判定規則", "rankHint": "左邊的號碼就是順序，用 ▲▼ 調整。", "availableThisWeek": "這週還可自動取用", "availablePercent": "池內這週還可自動取用 {{value}}%", "stalled": "目前沒有通過自動額度判斷的帳號；送出時仍會嘗試有效帳號。", "empty": "池是空的。從下面的帳號按「加入池」才會開始自動輪替。", "next": "下一個", "standby": "待命", "outside": "未加入池", "pause": "暫停", "resume": "恢復", "add": "加入池", "remove": "移出池", "moveUp": "往前一個順位", "moveDown": "往後一個順位", "burnable": "可燒 {{value}}%", "atGate": "已到閘門", "gateRead": "閘門 {{floor}}%", "gateLabel": "{{account}} 的每週窗閘門", "gateValue": "閘門 {{floor}}%，這週剩 {{left}}%", "saveFailed": "無法儲存額度池：{{detail}}", "reason": { "paused": "已暫停", "weeklyGate": "每週窗到閘門", "fiveHour": "5 小時窗用完", "missingQuota": "額度資料不全" }, "rule": { "smart": {"title": "智慧平衡與快取", "body": "以數小時為尺度修正各帳號累積用量的差距，並持續考慮 5 小時窗的消耗上限。依週額度與重置時間計算公平消耗速率，以實測有效 token 速率分配新對話，並立即預留負載。每次請求都比較平衡收益與快取重送成本；快取熱時優先留在原帳號，轉冷或壓縮後可重新分配，兩次移動至少間隔 30 分鐘。達到週閘門或 5 小時保留量時立即改用其他可用帳號。快取由上游控制；同分時依順位，無法辨識對話時也依順位。"}, "gate": { "title": "閘門是保留下限", "body": "燒到每週剩餘量等於閘門就停手；以下留給你自己，100% 就完全不給自動輪替使用。" }, "fiveHour": { "title": "5 小時窗唯讀", "body": "它是上游節流；歸零時暫時輪不到，重置後自動回來。" }, "order": { "title": "順序由你決定", "body": "號碼就是輪替順序，用 ▲▼ 調整；暫時用不了的帳號會被跳過，其餘帳號的先後不變。" }, "pause": { "title": "暫停與移出", "body": "暫停保留設定但暫不使用；移出後自動輪替不會碰它。" }, "reset": { "title": "不自動花 Reset", "body": "額度池不會自動消耗 Reset；手動重設後閘門維持原值。" }, "empty": { "title": "自動輪替無可用帳號", "body": "池內帳號都受限時，會嘗試手動選取的帳號，並顯示上游回傳的額度錯誤。" } } },
      "oauth": { "code": "授權碼", "loginPage": "登入頁面", "browserHint": "瀏覽器已開啟，完成授權後這裡會自動更新。", "copied": "授權碼已複製", "copyFailed": "複製失敗，請手動選取授權碼", "copy": "複製授權碼", "waiting": "等待授權…", "waitingBrowser": "等待瀏覽器授權", "login": "登入 ChatGPT", "refreshToken": "更新 Token", "logoutAll": "全部登出" },
      "account": { "active": "使用中", "authenticated": "已登入", "current": "目前帳號", "useThis": "改用這個" },
      "quota": { "failed": "額度查詢失敗", "loading": "額度查詢中", "retry": "重新查詢" }, "reset": { "show": "展開每張 Reset 的到期時間", "hide": "收起每張 Reset 的到期時間", "ledgerTitle": "用量上限重設", "noneUsable": "這個帳號沒有可用的 Reset。", "untitled": "Reset 額度", "spent": "已用掉", "lapsed": "已過期", "noExpiry": "上游沒有給到期時間", "failed": "Reset 查詢失敗", "loading": "Reset 查詢中", "use": "使用重置" },
      "grok": { "title": "Grok 帳號", "description": "Grok Build 的新請求會使用目前帳號。切換立刻生效，進行中的請求不會中途更換帳號。", "loginStatus": "登入狀態", "browserHint": "官方 Grok CLI 已啟動登入流程；完成授權後會自動加入帳號。", "loginIncomplete": "官方登入流程尚未完成。", "defaultAccount": "Grok CLI 預設帳號", "externalCli": "外部 CLI", "managed": "Vellum 管理", "reauthenticate": "重新驗證", "refreshModels": "重新偵測 Grok 模型", "unlink": "解除連結", "empty": "目前沒有可用的 Grok 帳號。", "add": "新增 Grok 帳號" },
      "opencode": { "title": "OpenCode Zen", "description": "填入 OpenCode Zen API key 連線，Vellum 會接上這把 key 能用的付費 Zen 模型。OpenCode 的免費模型只能在 OpenCode 官方 App 裡使用，所以這裡不提供。", "descriptionGo": "填入 OpenCode Go API key 連線。OpenCode Go 是另一個端點上獨立的小型模型庫，不含 OpenCode Zen 的 GPT／Claude／Gemini 等進階模型；如果你的 key 屬於 Go 訂閱，就選這個。", "catalog": "模型庫", "catalogZen": "OpenCode Zen", "catalogGo": "OpenCode Go", "catalogHint": "請選擇你實際擁有的方案。兩者都需要 API key；OpenCode 的免費模型只能在 OpenCode 官方 App 裡使用。", "apiKey": "OpenCode Zen API key", "apiKeyPlaceholder": "貼上 OpenCode Zen API key", "connect": "連線", "connecting": "連線中…", "connected": "已連線" },
      "addProvider": { "title": "加入 Provider", "steps": { "endpoint": "連接端點", "endpointHint": "取得 Provider 提供的模型清單。", "probe": "選擇並驗證模型", "probeHint": "先選擇要匯入的模型，再針對該模型驗證 Codex 協定能力。", "add": "加入", "addHint": "確認結果並加入 Codex 模型選單。" }, "endpoint": "端點網址", "apiKey": "API key（選填，加密存放）", "apiKeyPlaceholder": "本機或用帳號登入的端點可留空", "startProbe": "取得模型清單", "probing": "正在取得模型清單…", "add": "加入 Provider", "reprobe": "重新設定" },
      "probe": { "reachable": "可以連上", "wire": "API 協定", "modelCount": "偵測到 {{count}} 個模型", "modelsMissing": "偵測不到，請手動填寫", "context": "上下文視窗", "required": "需要填寫", "streaming": "串流", "supported": "支援", "unsupported": "不支援", "toolCalling": "Codex 工具協定", "typedToolCalls": "已驗證結構化工具呼叫", "toolCallingUnavailable": "未通過驗證", "chatOnly": "僅支援對話，無結構化工具呼叫", "reasoning": "推理內容", "detected": "已偵測", "notDetected": "未偵測到", "serverResume": "上游記住對話", "remembers": "會記住", "localHistory": "不記住，由 Vellum 補歷史", "detectedModels": "偵測到的模型", "selectionHint": "只有已勾選且通過驗證的模型會加入 Codex 模型選單。", "verifyToImport": "勾選以驗證工具呼叫", "verificationRequired": "需要進行能力驗證", "timeout": "偵測逾時", "unknown": "未知", "verifyModel": "驗證", "verifyingModel": "驗證中…",  "quotaWithRetry": "額度限制（HTTP 429 · 請於 {{seconds}} 秒後重試）", "unauthorized": "認證失敗（HTTP 401/403）", "protocolError": "協定格式錯誤", "toolCallMissing": "未產生結構化工具呼叫", "unsupportedOpenCodeProtocol": "目前尚未支援 Anthropic／Google 原生協定", "defaultModel": "預設模型", "defaultModelHint": "所有模型都會加入 Codex 選單；這裡只決定 Provider 建立後預先選用哪一個。", "select": "請選擇", "wireHint": "這是 Provider 接收請求的 API 協定，不是回應的 JSON 格式。", "manualPlaceholder": "偵測不到，請手動填寫", "settingsTitle": "端點偵測設定", "requestSize": "請求大小", "preferredWire": "優先 API 格式", "preferredWireValue": "先試 Responses，再退回 Chat Completions", "contextSource": "上下文長度來源", "contextSourceValue": "依序採用手動設定、端點回報、模型快取與 Codex 模型選單。", "history": "對話歷史保存", "historyValue": "當上游不提供工作階段續接時，由本機加密保存對話歷史。" },
      "modelCatalog": { "rename": "改名", "renameProvider": "Provider 顯示名稱", "renameModel": "模型顯示名稱", "renameHint": "只改顯示名稱。送給 Provider 的仍是上游 id，Codex 既有的路由也不受影響。", "allowPrivateNetworkHttp": "允許明文 HTTP 連到私有網路", "allowPrivateNetworkHttpHint": "給區網或 Tailscale 之類的位址用的：預設拒絕明文 HTTP 連到非本機端點，開啟後才能連到私有網路（LAN、CGNAT、Tailscale）位址；仍然拒絕連到公開網際網路。", "renameModelPlaceholder": "留空就顯示上游 id", "renameSave": "儲存", "renameCancel": "取消", "deprecated": "已下架", "vision": "圖片", "visionOn": "這個模型可接受圖片輸入", "visionOff": "這個模型只吃文字；勾選後 Codex 才會開放附圖", "visionHint": "圖片支援沒辦法可靠地偵測——純文字的端點收到圖片照樣回 200，然後讓模型自己編答案。請依模型實際支援的能力勾選。", "tokenUnit": "token", "effort": "推理強度", "responses": "Responses", "chat": "Chat Completions", "title": "模型選單", "hint": "已勾選的模型將加入 Codex 模型選單。", "empty": "還沒有 Provider。用上面的流程加入第一家。", "countSelected": "{{selected}} / {{total}} 個", "count": "{{count}} 個", "unknownWindow": "視窗未知", "reasoning": "推理", "noReasoning": "無推理", "auto": "自動", "capabilityMissing": "尚未取得此 Provider 的模型能力資料。", "recent": "最近使用", "reprobe": "重新偵測能力", "reprobeInProgress": "正在驗證 {{count}} 個已選模型…", "reprobeSummary": "已驗證 {{succeeded}}/{{targeted}} 個已選模型", "reprobeSummaryWithFailures": "已驗證 {{succeeded}}/{{targeted}} 個已選模型，{{failed}} 個失敗", "effortNotProbed": "尚未偵測", "effortUnverified": "無法驗證", "effortReasonIgnored": "Provider 對刻意送出的無效推理強度也回傳成功，因此無法證明 low／medium／high 等層級真的生效。重複偵測通常不會改變結果。", "effortReasonQuota": "推理強度偵測被 Provider 額度或帳號權限擋下{{detail}}", "effortReasonProvider": "推理強度偵測期間發生 Provider 錯誤、逾時或回應不完整{{detail}}", "effortReasonUnknown": "這次推理強度偵測沒有取得足以判斷支援層級的證據{{detail}}", "retryEffortProbe": "重試推理強度偵測", "footerNote": "啟用與停用會立刻存檔，但要重新啟動 Proxy 才會生效；模型選單則要重新啟動 Codex 才會重讀。兩者都還沒完成前，狀態會顯示「待生效」。", "windowEdit": "設定最大上下文長度", "windowHint": "設定這個模型的最大上下文長度", "windowAuto": "自動", "windowManual": "這是你手動設定的值；清空後就改回偵測到的值。", "windowUnavailable": "這個模型還沒進 Codex 選單，沒有地方可以設。", "windowInvalid": "最大上下文長度要填大於 0 的數字，留空則改回自動。", "windowSaveFailed": "最大上下文長度存不進去：{{detail}}" }
    }
  },
  "log": {
    "title": "紀錄",
    "activityTitle": "Token 活動",
    "loading": "正在讀取紀錄…",
    "heading": "Token 使用量與請求紀錄",
    "days_one": "{{count}} 天",
    "days_other": "{{count}} 天",
    "boot_one": "已啟動 {{count}} 次 · PID {{pid}} · 上次啟動 {{time}}",
    "boot_other": "已啟動 {{count}} 次 · PID {{pid}} · 上次啟動 {{time}}",
    "bootFirst": "首次啟動 · PID {{pid}}",
    "stats": {
      "total": "累計 Token 數",
      "peak": "Token 峰值",
      "longestRequest": "最長請求時間",
      "currentStreak": "目前連續紀錄",
      "longestStreak": "最長連續紀錄"
    },
    "providers": {
      "title": "各 Provider 累計 Token 數",
      "note": "OpenAI 對齊 Codex 個人檔案；第三方依上游回傳的 input + output 計算",
      "others": "其他 Provider", "fromProfile": "取自 Codex 個人檔案", "segmentAria": "{{provider}}：佔累計 Token 的 {{percent}}，{{value}}", "accountCount_one": "（{{count}} 個帳號）",
      "accountCount_other": "（{{count}} 個帳號）"
    },
    "tokens": "{{value}} Token",
    "requests": {
      "title": "請求明細",
      "note": "只讀最近 {{count}} 筆",
      "empty": "還沒有請求紀錄。Codex 送出第一個請求後就會出現在這裡。",
      "filterEmpty": "目前的篩選條件沒有符合的請求。",
      "filter": { "statusAll": "全部", "statusFailed": "只看失敗", "providerAll": "全部 Provider" },
      "cached": "快取 {{percent}}%",
      "connection": "conn {{id}}",
      "streamQualityTitle": "串流品質：{{quality}}",
      "streamQuality": {
        "incremental": "增量",
        "end_flush": "結束時一次輸出",
        "buffered": "緩衝",
        "no_delta": "無增量"
      },
      "subagentChildren_one": "{{count}} 個子代理",
      "subagentChildren_other": "{{count}} 個子代理",
      "subagentChildrenTitle_one": "定位 {{count}} 個已派生的子代理執行",
      "subagentChildrenTitle_other": "定位 {{count}} 個已派生的子代理執行"
    },
    "systemEvents": { "title": "系統事件" },
    "compaction": {
      "title": "壓縮",
      "note": "自動壓縮判定，與請求列分開顯示",
      "empty": "還沒有壓縮事件。",
      "tokens": "{{before}} → {{after}}",
      "items": "項目 {{before}} → {{after}}",
      "threshold": "門檻 {{percent}}%",
      "window": "{{active}} / {{window}} 上下文",
      "checkpoint": "checkpoint {{id}}（第 {{generation}} 代）",
      "noCheckpoint": "無持久化 checkpoint（stateless）"
    },
    "subagent": {
      "title": "子代理",
      "note": "每列一個子代理執行 —— 展開查看 requested → child → completed 的時間軸",
      "empty": "還沒有子代理執行紀錄。",
      "summary": { "label": "子代理執行摘要", "total": "共 {{count}} 個", "completed": "完成 {{count}}", "active": "執行中 {{count}}", "attention": "需注意 {{count}}" },
      "call": "call {{id}}",
      "child": "child {{id}}",
      "parent": "父層 {{id}}",
      "locateParent": "定位父層請求（{{id}}）",
      "locateChild": "定位子層請求（{{id}}）",
      "requestedAt": "請求 {{time}}",
      "completedAt": "結束 {{time}}",
      "linkLabel": "關聯：{{value}}",
      "outcome": "結果：{{value}}",
      "error": "錯誤：{{value}}",
      "unknownModel": "未知模型",
      "state": {
        "requested": "已請求",
        "running": "執行中",
        "completed": "已完成",
        "failed": "失敗",
        "cancelled": "已取消",
        "ambiguous": "無法確認",
        "unlinked": "未關聯"
      },
      "link": {
        "exact": "精確關聯",
        "heuristic": "推測關聯",
        "unlinked": "未關聯"
      },
      "timeline": {
        "requested": "已請求",
        "child": "子請求",
        "completed": "已完成",
        "pending": "等待中",
        "noChildLink": "找不到對應子請求"
      }
    },
    "invokes": {
      "title": "桌面呼叫",
      "note": "最近 {{count}} 次 Tauri invoke —— 成功與失敗",
      "empty": "此工作階段尚未記錄桌面呼叫。",
      "ok": "ok",
      "error": "error"
    },
    "errors": {
      "partialRefresh": "部分資料更新失敗：{{detail}}"
    }
  },
  "onboarding": {
    "acts": { "what": "認識", "connect": "連線", "features": "功能", "launch": "啟動" },
    "folio": { "1": "一", "2": "二", "3": "三", "4": "四" },
    "ui": { "providerSeparator": "、", "back": "回上一幕", "skipHint": "一家都沒接也可以先過，之後在「模型」頁加。", "skip": "先跳過", "continue": "繼續", "enter": "進入 Vellum", "enterWithoutProxy": "先不啟動，直接進去", "start": "開始", "skipSetup": "我設定過了，直接進去", "unwritten": "第 {{step}} 幕，尚未進行", "visited": "（已讀過，可回去）", "login": "登入", "collapse": "收起", "fillEndpoint": "填端點", "connected": "已接上", "unavailable": "不可用", "waitingAuth": "等待授權", "notConnected": "未連線", "waitingAuthEllipsis": "等待授權…", "addAnother": "再接一個", "enterCode": "在瀏覽器輸入這組代碼", "providerType": "Provider 類型", "customEndpoint": "自訂 API 端點", "opencodeHint": "OpenCode Zen 使用官方固定端點。只需輸入 API key，Vellum 會取得並驗證相容模型。", "opencodeApiKey": "OpenCode Zen API key", "opencodeApiKeyPlaceholder": "貼上 OpenCode Zen API key", "displayName": "顯示名稱", "displayNamePlaceholder": "例如 自架 vLLM", "endpoint": "端點", "optionalPlaceholder": "不需要就留空", "endpointHint": "留空代表這個端點不驗證。", "probing": "偵測中…", "probeAndAdd": "偵測並加入", "notConnectedYet": "尚未接上" },
    "overture": { "lead": "刮掉，重寫。", "history": "中世紀的犢皮紙很昂貴，寫滿後會刮掉重寫，而刮不乾淨的舊字跡仍會從底下透出來。", "mission": "這個程式做的是同一件事：上下文滿了不截斷，重寫一次，該留的留著。", "subtitle": "一個只跑在你機器上的 Codex 代理 · 接下來四幕，都寫在這一張紙上" },
    "what": { "axisTargets": "ChatGPT ／ Grok ／ 自訂", "title": "它站在中間", "lead": "Codex 照常打原本的端點。Vellum 在中間把請求轉給你選的 Provider——換 Provider、換模型、調整上下文，都不必動到 Codex 設定檔。", "axisAria": "Codex CLI 經由本機 Vellum Proxy 連到 ChatGPT、Grok 或自訂端點", "client": "你在用的", "local": "本機 · 不外送", "answering": "實際回答的", "noConfigTitle": "不動設定檔", "noConfigBody": "啟動時接管 Codex 端點，停止時原樣還原。不必手改 config，也不會留下改到一半的狀態。", "noTruncateTitle": "不做硬性截斷", "noTruncateBody": "接近門檻時，會先把對話整理成包含目標、已完成事項與下一步的檢查點，再繼續往下走，而不是砍掉前面的歷史。", "privacy": "全部在這台機器上。Vellum 沒有伺服器，你的對話不會經過我們；憑證加密後存在本機。" },
    "connect": { "title": "接上一家", "lead": "一家就夠開始。之後可以再加，也可以同時開著好幾家——不同工作階段走不同 Provider，額度快用完的那家會先被看見。", "chatgptClaim": "用你原本的訂閱額度", "chatgptDetail": "走官方裝置碼登入，不需要 API key。訂閱內的 Reset 額度也會帶進來，之後可在「模型」頁使用。", "grokClaim": "走官方 CLI 的登入流程", "grokDetail": "需要這台機器已裝好 Grok CLI。登入後可以掛多個帳號，額度分別計算。", "grokUnavailable": "尚未安裝 Grok CLI，或目前無法偵測。", "customName": "自訂端點", "customClaim": "任何 OpenAI 相容的服務", "customDetail": "填端點與 API key，Vellum 會自動偵測可用的模型與上下文長度。自架、代理、第三方服務都走這條。", "codexToolProtocolUnavailable": "端點可以連線，但沒有模型回傳 Codex 可執行的結構化工具呼叫。請先在 vLLM、Ollama 或 llama.cpp 設定好工具呼叫，再加入 Codex。", "credentialNote": "憑證用系統金鑰鏈加密後存在本機，不會寫進 Codex 設定檔，也不會出現在紀錄裡。" },
    "features": { "title": "這些已經開著", "lead": "不需要額外設定就會生效。這一幕只讓你知道它們在哪裡，以及之後要去哪一頁修改。", "resetTerm": "Reset 額度\n直接在這裡用", "modelsPage": "模型", "resetBody": "ChatGPT 帳號的 Reset 額度直接寫在帳號那一列，按下去消耗一筆，用完立刻重新查。", "sessionTerm": "每個視窗\n各算各的", "todayPage": "現況", "sessionBody": "同時開好幾個 Codex 視窗時，每個視窗有自己的對話與上下文視窗。現況頁會優先顯示最接近壓縮門檻的那一個，而不是平均成一個數字。" },
    "launch": { "title": "把 Codex 接過來", "runningTitle": "已經走 Vellum 了", "lead": "啟動後 Vellum 會接管 Codex 端點設定，停止時原樣還原。這個動作可以隨時撤回。", "runningLead": "端點已經接管，請求會轉給你接上的 Provider。停止時會回到安裝 Vellum 之前的設定。", "startProxy": "啟動 Proxy", "noProviderHint": "一家都還沒接上——可以先啟動，但要等接上後才會有模型回答。", "connectedProviders": "接上的 Provider", "howToStart": "怎麼開始用", "howToStartValue": "開一個新的 Codex 視窗。已經開著的要重新啟動才會走 Vellum。", "howToStop": "怎麼停", "howToStopValue": "在「現況」頁按「停止 Proxy 並還原 Codex」", }
  }
};

export default zhTW;
