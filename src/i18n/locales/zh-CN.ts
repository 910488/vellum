import type { ResourceTree } from "../resources";

const zhCN: ResourceTree = {
  "requestErrors": {"quota": "额度用完或请求被限流。", "auth": "登录验证被拒绝，请重新登录。", "cancelled": "请求已取消或连接已关闭。", "protocol": "无法读取上游响应。", "rejected": "请求被上游拒绝。", "unavailable": "上游服务暂时故障。", "other": "请求失败，请查看技术资料。", "retryAfter": "至少等待 {{time}} 后再重试。", "retries": "已重试 {{count}} 次。", "reasons": {"unsupported": "包含不支持的请求选项。", "tools": "工具定义不符合要求的格式。", "continuation": "找不到上一条响应。", "context": "对话超出上下文限制。", "policy": "内容被上游政策拒绝。"}},
  "quotaActions": {"resetCount": "重置次数：{{count}}", "resetHint": "展开可用的重置券；查看列表不会消耗券。", "fiveHourHint": "切换 5 小时窗口自动管理；不会立即消耗重置券。"},
  "tabPolish": {
    "details": "详细信息",
    "loginExpired": "登录已失效，请重新登录。",
    "rateLimited": "Grok 暂时限流（429），稍后会自动重试。",
    "genericError": "操作未完成，请查看详细信息后重试。",
    "settingsTitle": "设置",
    "settingsIndex": "设置分类",
    "groups": {
      "general": "常规与显示",
      "network": "连接与网络",
      "diagnostics": "诊断与恢复"
    },
    "logLead": "查看用量趋势、请求结果和执行记录。",
    "time": {
      "hoursMinutes": "{{hours}} 小时 {{minutes}} 分",
      "minutesSeconds": "{{minutes}} 分 {{seconds}} 秒",
      "seconds": "{{seconds}} 秒"
    },
    "headers": {
      "time": "时间",
      "model": "服务商／模型",
      "tokens": "输入 → 输出",
      "cache": "缓存",
      "duration": "耗时",
      "status": "结果"
    },
    "moreActions": "更多账号操作",
    "fiveHourOn": "5 小时窗口自动重置：开",
    "fiveHourOff": "5 小时窗口自动重置：关",
    "domainRules": "{{count}} 条域名访问规则",
    "allowed": "允许：{{domains}}",
    "blocked": "阻止：{{domains}}",
    "anyDomain": "所有域名",
    "noBlocked": "无",
    "technical": "技术信息",
  },
  "common": { "expiresAt": "到期时间：{{month}}月{{day}}日 {{time}}（{{zone}}）", "expiredAlready": "已过期", "expiresInMinutes": "剩 {{value}} 分钟", "expiresInHours": "剩 {{value}} 小时", "expiresInDays": "剩 {{value}} 天","emDash": "—", "none": "—", "listSeparator": "；", "itemSeparator": "、", "loading": "读取中…", "processing": "处理中…", "refreshing": "更新中…", "refresh": "刷新", "save": "保存", "cancel": "取消", "close": "关闭", "remove": "移除", "enabled": "启用", "disabled": "停用", "yes": "是", "no": "否", "provider": "Provider", "model": "模型", "justNow": "刚刚", "minutesAgo": "{{count}} 分钟前", "hoursAgo": "{{count}} 小时前", "daysAgo": "{{count}} 天前", "resetAt": "{{month}}月{{day}}日 {{time}} 重置", "previousPage": "上一页", "nextPage": "下一页", "pageOf": "第 {{page}} / {{total}} 页", "shortcutTitle": "{{label}}（Ctrl+{{n}}）", "statusUpdateFailed": "状态更新失败：{{detail}}", "visible": "显示", "hidden": "隐藏", "totalItems_one": "共 {{count}} 条", "totalItems_other": "共 {{count}} 条", "itemsNeedAttention_one": "个项目需要处理", "itemsNeedAttention_other": "个项目需要处理", "notice": {"info": "提示", "warn": "注意", "error": "失败"},},
  "navigation": {
    "mainAria": "主导航",
    "today": {
      "label": "现状",
      "title": "现状",
      "blurb": "Proxy、Provider 与额度状态"
    },
    "models": {
      "label": "模型",
      "title": "模型",
      "blurb": "Provider 与 Codex 模型菜单"
    },
    "log": {
      "label": "记录",
      "title": "记录",
      "blurb": "Token 统计与请求记录"
    },
    "updates": {
      "label": "更新",
      "blurb": "检查、下载并安装更新"
    },
    "settings": {
      "label": "设置",
      "title": "设置",
      "blurb": "显示、网络与诊断设置"
    }
  },
  "status": {
    "live": "生效中",
    "pending": "待生效",
    "off": "已停用",
    "reading": "读取中…",
    "proxyStopped": "Proxy 未启动",
    "codexNotManaged": "Codex 未导向 Vellum",
    "lastSuccessfulRequest": "最近成功请求",
    "defaultRoute": "默认路由",
    "noProviderYet": "还没有 Provider",
    "quotaRemaining": "额度剩 {{percent}}%",
    "restartCodexRequired": "需重启 Codex",
    "restartReasonBridge": "Codex 与 Vellum 的连接需要重新启动 Codex 才能恢复",
    "updateAvailable": "更新可用",
    "updateWaitingRestart": "已下载，下次启动时应用",
    "updateFailed": "更新失败或已回退",
    "remedy": {
      "startProxy": "启动 Proxy 后生效",
      "restartProxy": "重启 Proxy 后生效",
      "restartCodex": "重启 Codex 后会出现在模型菜单"
    }
  },
  "vocabulary": {
    "quotaUnavailable": "这个端点不提供额度查询",
    "source": {
      "override": "你手动填的值",
      "modelCache": "Provider 的模型缓存",
      "catalog": "Codex 模型菜单",
      "fallback": "保底值"
    }
  },
  "quota": {
    "lunaReserve": "Luna Reserve",
    "period": {
      "week": "周额度",
      "month": "月额度",
      "hours_one": "{{count}} 小时额度",
      "hours_other": "{{count}} 小时额度",
      "days_one": "{{count}} 天额度",
      "days_other": "{{count}} 天额度",
      "unspecified": "使用额度"
    },
    "remainingLabel": "{{period}}剩余 {{remaining}}%"
  },
  "heatmap": {
    "tokens": "{{value}} 个 token",
    "gridAria": "token 用量热区图 · {{mode}}",
    "mode": {
      "daily": "每日",
      "weekly": "每周",
      "cumulative": "累计"
    },
    "monthLabel": "{{month}}月",
    "aria": "使用量热区图",
  },
  "runtime": {"notice": {"codexConfigStillPointedAtVellum": "Codex 的配置仍指向 Vellum。启动 Proxy 后重新启动 Codex App 即可继续使用。", "codexRunning": "Codex 正在运行；请重新启动以载入 Proxy 与模型菜单", "proxyStoppedCodexRestartRequired": "Proxy 已停止并还原设置；请重新启动 Codex 以离开旧的 Proxy／Bridge 连接", "codexRestartDetected": "已检测到 Codex 重新启动；Proxy 与模型菜单已载入", "routesAndCatalogUpdated": "Provider 设置与模型菜单已更改；重新启动 Vellum Proxy 与 Codex 后生效", "catalogRestored": "已还原模型菜单；Codex 需要重新启动", "catalogUpdated": "模型菜单已更新", "enhancedBridgeLost": "Codex 与 Vellum 的连接中断，目前无法发送消息。重新启动 Codex 即可恢复。", "enhancedDesktopRuntimeChanged": "Codex 的连接设置已更改；请重新启动 Codex 以应用", "enhancedLaunchCoreRepaired": "Codex Desktop 已更新内核，Vellum 已自动重启 Proxy 并准备好新的启动配置；请重新启动 Codex（原启动 {{launchId}}）", "enhancedLaunchCoreRepairFailed": "Codex Desktop 更新后，Vellum 无法自动重启 Proxy：{{reason}}。请手动重启 Proxy，再重新启动 Codex。", "officialAccountSwitchNativePlane": "Vellum 的账号切换不会改变 Codex Desktop 自身登录的账号", "enhancedDesktopBridgeReady": "Codex 已重新启动，并已连上 Vellum（启动 {{launchId}}）", "enhancedDesktopBridgeFailed": "Codex 已重新启动，但没有连上 Vellum：{{reason}}", "enhancedDesktopRuntimeNotArmed": "Proxy 已启动，但没有准备好 Codex 与 Vellum 的连接。原因：{{detail}}", "enhancedDesktopBridgeNotObserved": "Codex 已重新打开，但还没有连上 Vellum（启动 {{launchId}}）", "routeHotSwapped": "路由已即时切换", "slotSwitched": "{{slot}} 已切换至 {{model}}", "restartSucceeded": "Codex 已安全重新启动；新的运行时设置已加载", "restartNotDetected": "已发出启动 Codex 的请求，但 5 秒内没有检测到 App；请手动打开", "restartProcessCloseTimedOut": "Codex 未在 {{seconds}} 秒内完全关闭；已取消重新启动。选择「仍要重启」会强制结束 Codex，可能丢失尚未写入磁盘的内容。", "restartProcessStillRunning": "Codex 尚未完全退出（退出代码 {{exitCode}}）；已取消重新启动。选择「仍要重新启动」会强制结束 Codex，可能丢失尚未写入磁盘的内容。", "restartBlockedByActiveRequests_one": "仍有 {{count}} 个请求执行中", "restartBlockedByActiveRequests_other": "仍有 {{count}} 个请求执行中", "restartBlockedByCodexTurn_one": "Codex Desktop 有 {{count}} 个对话正在进行；现在重启会丢失它还没写入磁盘的内容", "restartBlockedByCodexTurn_other": "Codex Desktop 有 {{count}} 个对话正在进行；现在重启会丢失它们还没写入磁盘的内容", "restartBlockedByLifecycle": "Proxy 正在启动、停止或更改设置，请稍后再试", "restartTimedOut": "重启在 3 分钟内没有完成，已放弃；已恢复接受新请求", "restartExecutableMissing": "找不到可验证的 Codex App 执行文件", "restartExecutableInvalid": "Codex App 执行文件不存在或不是绝对路径", "restartUnavailableInPreview": "浏览器预览不会重新启动 Codex", "usageOAuthNotConfigured": "Vellum 尚未配置 OpenAI OAuth；OpenAI 的用量暂以 Proxy 记录推算", "usageProfileUnavailable_one": "{{count}} 个 OpenAI OAuth 账号的 Codex Token 统计暂时无法读取", "usageProfileUnavailable_other": "{{count}} 个 OpenAI OAuth 账号的 Codex Token 统计暂时无法读取", "webSearchDisabledMissingBraveKey": "由于未设置 Brave Search API 密钥，第三方网页搜索已被停用。请在设置中添加密钥以重新启用。"},},
  "settings": {
    "language": {
      "title": "语言",
      "blurb": "选择界面语言。选「跟随系统」会按操作系统语言自动判定。",
      "option": {
        "system": "跟随系统",
        "zh-TW": "繁體中文",
        "zh-CN": "简体中文",
        "en": "English",
        "ja": "日本語"
      },
    },
    "theme": {
      "title": "外观",
      "blurb": "浅色或深色。选「跟随系统」会按 Windows／macOS 的设置。",
      "option": {
        "system": "跟随系统",
        "light": "浅色",
        "dark": "深色"
      }
    },
    "page": { "saved": "设置已保存",
      "webSearch": { "title": "网页搜索", "toggle": "启用第三方 Provider 网页搜索", "description": "启用后，非官方 Provider 可使用 Codex 网页搜索工具，查询由 Brave Search 处理。停用时，Vellum 会在转发请求前移除搜索工具。OpenAI 官方 Provider 使用原生搜索服务，不受此设置影响。", "braveKey": "Brave Search API 密钥", "braveKeySaved": "已设置；输入新密钥即可更新", "braveKeyPlaceholder": "输入 Brave Search API 密钥", "braveKeyHint": "API 密钥会以加密形式存储在本机，不写入常规设置文件，也不会提供给模型。", "reach": "网页访问范围", "reachOption": { "indexed": "仅使用索引结果", "live": "允许获取公开网页" }, "reachHint": { "indexed": "模型仅接收搜索后端返回的标题与摘要，不获取原始网页内容。", "live": "模型可获取搜索结果中的公开 HTTP(S) 网页；本机、私有网络及云端元数据地址均会被拦截。" }, "probe": "搜索连接测试", "probeAction": "执行测试", "probing": "正在测试…", "probeHint": "发送最小查询以验证 Brave Search 的连接与响应状态。", "probeOk": "Brave Search 已返回 {{count}} 条结果", "probeEmpty": "Brave Search 连接正常，但未返回搜索结果", "probedAt": "{{when}}完成测试", "needsBraveKey": "网页搜索已启用，但尚未设置 Brave Search API 密钥；添加密钥前查询会一直失败。", "domainAllow": "允许列表", "domainBlock": "阻止列表", "domainHint": "每行输入一个域名。两份列表均为空时不限制域名；设置允许列表后，搜索结果仅保留列表内的域名。" },
      "dashboard": { "title": "仪表板 Provider 显示设置", "note": "已选择 {{count}} 家。只影响现状页显示，不会启用或停用任何 Provider。", "disabledVisible": "显示（已停用）" },
      "restore": { "title": "还原 Codex 原始设置", "description": "移除 Vellum 写入 Codex 的 Proxy 网址、boundary key 和模型菜单项目，并还原原本的默认 Provider。为了让你既有的 Vellum 对话仍能在原生 Codex 中打开，会保留一个不经过 Proxy、直接连接 OpenAI 的兼容 Provider。登录凭证、聊天记录、项目分组和工作区数据都保持不变。", "action": "还原 Codex 原始设置", "cleared": "已还原", "result": "结果", "nothingToClear": "Codex 中没有 Vellum 写入的设置，不需要还原", "preserved": "未修改：{{items}}。" },
      "updates": {"simple": {"versionLabel": "当前版本 Vellum {{version}}", "state": {"current": "已是最新版本", "currentChecked": "已是最新版本 · 上次检查 {{time}}", "checking": "正在检查更新…", "downloading": "正在后台下载 · {{percent}}%", "ready": "已下载完成。关闭 Vellum 时会自动安装，也可以现在就重新启动。", "scheduled": "已安排：{{work}}结束后，Vellum 会自动重新启动并更新。", "failed": "更新没有完成：{{reason}}", "unsigned": "这个版本没有更新签名，无法自动更新。请手动安装一次新版，之后就会自动更新。", "available": "有新版本可以更新。", "scheduledSoon": "已安排：进行中的工作都已结束，Vellum 即将重新启动并更新。", "installing": "正在安装…", "updated": "已更新到 {{version}}。",}, "busy": {"turns_one": "{{count}} 段 Codex 对话", "turns_other": "{{count}} 段 Codex 对话", "requests_one": "{{count}} 个请求", "requests_other": "{{count}} 个请求", "and": "与 "}, "action": {"check": "检查更新", "checking": "检查中…", "cancel": "取消下载", "restart": "立即重新启动并更新", "unschedule": "取消安排", "retry": "重试", "downloads": "打开下载页", "notes": "版本说明", "update": "下载并更新", "restarting": "正在重新启动…", "repair": "用缓存安装包修复"}, "auto": "自动更新", "autoHint": "在后台下载新版，关闭 Vellum 时安装。不会中断进行中的对话。", "early": "抢先体验版", "earlyHint": "每日构建，比正式版更早拿到修复，也可能不稳定。", "notesTitle": "版本说明", "downloadBytes": "{{downloaded}} MB / {{total}} MB"}, "title": "软件更新", "actionFailed": "更新操作失败：{{error}}", "reason": {"githubRateLimited": "GitHub 暂时限制了查询次数，稍后会自动重试。", "unknown": "原因不明，请稍后再试。", "proxyBusy": "Proxy 还有请求在处理中，请等它完成后再试。", "coreBusy": "Codex 还有任务在运行，请等它完成后再试。", "nothingStaged": "没有已下载、可安装的更新。", "desktopInstallDidNotComplete": "安装程序没有完成，Vellum 仍是旧版本。请重新下载后再试。", "intelMacUnsupported": "尚未支持 Intel Mac。", "missingAsset": "此版本没有适用于这个平台的安装包。", "desktopInstallIncomplete": "更新没有完整应用：安装的文件缺失或与这个版本不符。请用缓存的安装包重新安装；会先等待进行中的对话结束。"},},
      "advanced": { "title": "重新启动与模型菜单", "activeRequests": "进行中的请求", "drainTitle": "停止接收新请求", "draining": "已停止接收新请求；正在等待已有请求完成", "accepting": "目前正常接收请求", "drainHint": "不会中断进行中的请求；启用后，Vellum 会拒绝新请求，直到手动恢复。", "resume": "恢复接收请求", "stop": "停止接收新请求", "catalogVersion": "当前菜单版本", "notCreated": "尚未建立", "restartTitle": "重启 Codex", "restartHint": "安全结束已有请求后重启 Codex。", "restartAction": "重启 Codex", "restarting": "正在等待进行中的请求、关闭 Codex，再等它重新连上 Vellum（最多 90 秒）…", "restartingAction": "正在重启…", "restartAnyway": "仍要重启", "catalogHistory": "模型菜单版本记录", "rollback": "还原", "noVersions": "还没有可还原的版本。每次更新模型菜单都会自动保留一份。", "restartRequired": "重启后生效", "applied": "最近的状态" },
      "logs": { "title": "诊断日志", "description": "将 Vellum 与 Proxy 保留的文本日志导出为 ZIP。导出时会再次遮蔽密钥、Token 与用户路径；不包含凭证、设置、聊天记录或数据库。", "export": "导出全部日志 ZIP", "exporting": "正在导出…", "exported": "已导出至 {{path}}", "hint": "ZIP 会保存到下载文件夹，并附带文件清单与截断记录。" },
      "app": { "title": "应用程序控制", "exit": "退出 Vellum", "exitHint": "退出会停止 Proxy 并恢复 Codex 原始连接设置；聊天记录和项目不受影响。" },
      "errors": { "partialRefresh": "部分数据更新失败：{{detail}}", "restore": "还原失败：{{detail}}", "drain": "无法更新是否接收新请求：{{detail}}", "restart": "无法重启 Codex：{{detail}}", "rollback": "无法还原模型菜单：{{detail}}", "webSearchSave": "无法保存网页搜索设置：{{detail}}", "logExport": "无法导出诊断日志：{{detail}}" }
    }
  },
  "today": {
    "title": "现状",
    "loading": "正在读取状态…",
    "noSuccessfulRequest": "尚无成功请求",
    "addProvider": "加入 Provider",
    "providerTokens": "当前 Provider 累计 Token",
    "requests_one": "{{count}} 次请求",
    "requests_other": "{{count}} 次请求",
    "lastActivity": "最后活动",
    "proxy": { "start": "启动 Proxy", "stopRestore": "停止 Proxy 并还原 Codex" },
    "quota": {
      "tightest": "周额度剩最少的 Provider",
      "remaining": "额度剩余",
      "noData": "目前没有 Provider 回报额度"
    },
    "context": {
      "nearestThreshold": "最接近压缩门槛的会话",
      "usage": "上下文用量",
      "threshold": "压缩门槛 {{percent}}%",
      "compactThreshold": "压缩门槛",
      "averageTurn": "平均每轮",
      "atRate": "按此速度",
      "trend": "上下文用量趋势"
    },
    "sessions": { "title": "会话", "count": "{{live}} 个活动中 / 共 {{total}} 个", "rest": "其他会话", "untitled": "未命名会话" },
    "providers": {
      "title": "Provider 状态",
      "noModels": "没有可用模型",
      "quotaFailed": "额度查询失败",
      "notQueried": "还没查过",
      "lastChecked": "{{since}}查询",
      "refreshTitle": "重新查询 {{provider}} 的额度",
      "querying": "查询中…",
      "refresh": "重新查询",
      "empty": "没有要显示的 Provider。到「设置」勾选，或到「模型」新增一家。"
    },
    "health": {
      "title": "连接质量",
      "connectionReuse": "连接复用",
      "reusing_one": "复用中 · {{count}} 条连接",
      "reusing_other": "复用中 · {{count}} 条连接",
      "notReusing": "未复用",
      "firstByte": "首字延迟",
      "reasoning": "推理内容",
      "history": "历史保存",
      "historyValue_one": "{{days}} 天 · 已加密",
      "historyValue_other": "{{days}} 天 · 已加密"
    },
    "headroom": {
      "exceeded": "已超过门槛，下个对话回合将触发压缩",
      "noEstimate": "尚无对话回合可供估算",
      "estimate_one": "预计还可进行 {{count}} 个对话回合",
      "estimate_other": "预计还可进行 {{count}} 个对话回合"
    },
    "errors": {
      "partialRefresh": "部分数据更新失败：{{detail}}",
      "quotaRefresh": "额度查询失败：{{detail}}",
      "proxyOperation": "Proxy 操作失败：{{detail}}"
    }
  },
  "models": {
    "title": "模型",
    "ui": {
      "catalogTitle": "设置 Codex 模型菜单", "catalogHint": "先连接账号或 Provider，再挑出要送进 Codex 模型菜单的模型。", "wireUnknown": "无法自动判断，请选择", "customProvider": "自定义 Provider", "errors": { "partialRefresh": "部分数据更新失败：{{detail}}", "noReset": "目前没有可用的 Reset。", "resetSuccess": "OpenAI 额度已重置。", "resetCompleted": "Reset 已完成（{{code}}）。", "resetFailed": "Reset 失败：{{detail}}", "resetLookupFailed": "Reset 查询失败：{{detail}}", "oauthExpired": "授权码已过期，请重新登录。", "oauthLoginFailed": "ChatGPT 登录失败：{{detail}}", "oauthSwitchFailed": "无法切换 ChatGPT 账号：{{detail}}", "oauthRemoveFailed": "无法移除 ChatGPT 账号：{{detail}}", "oauthRefreshFailed": "无法更新 ChatGPT 登录：{{detail}}", "oauthLogoutFailed": "无法登出 ChatGPT：{{detail}}", "probeFailed": "无法探测此端点：{{detail}}", "opencodeApiKeyRequired": "请输入 OpenCode Zen API key。", "opencodeConnectFailed": "无法连接 OpenCode Zen：{{detail}}", "modelProbeFailed": "无法验证 {{model}}：{{detail}}", "modelToolProbeFailed": "{{model}} 未返回 Codex 可用的结构化工具调用。", "routeRefreshFailed": "无法更新 Provider 状态：{{detail}}", "reprobeFailed": "重新探测能力失败：{{detail}}", "routeRemoveFailed": "无法移除 Provider：{{detail}}", "providerModelRequired": "每个 Provider 至少要保留一个模型。", "catalogRefreshFailed": "无法更新 Codex 模型菜单：{{detail}}", "wireRequired": "无法自动判断 API 协议，请选择 Responses API 或 Chat Completions。", "modelRequired": "未探测到模型名称，请手动填写。", "routeAddFailed": "无法加入 Provider：{{detail}}", "grokLoginFailed": "Grok 登录失败：{{detail}}", "grokStartFailed": "无法启动 Grok 登录：{{detail}}", "grokCancelFailed": "无法取消 Grok 登录：{{detail}}", "grokSwitchFailed": "无法切换 Grok 账号：{{detail}}", "grokRefreshFailed": "无法更新 Grok 账号：{{detail}}", "grokRemoveFailed": "无法移除 Grok 账号：{{detail}}", "detectAttention": "需补充", "detectFact": "已探测" },
      "confirm": {
        "removeAccount": { "title": "移除 ChatGPT 账号", "confirmLabel": "移除账号", "factAccount": "账号", "factEffect": "影响", "effectValue": "Vellum 会忘记这个账号的登录凭证；要再用它需要重新登录。" },
        "logoutAll": { "title": "登出所有 ChatGPT 账号", "confirmLabel": "全部登出", "factAccount": "账号", "factEffect": "影响", "accountsValue": "所有已连接的 ChatGPT 账号", "effectValue": "每个账号都会从 Vellum 移除，之后都需要重新登录。" },
        "removeGrokAccount": { "title": "移除 Grok 账号", "confirmLabel": "移除账号", "factAccount": "账号", "factEffect": "影响", "effectValue": "Vellum 会忘记这个账号的登录凭证；要再用它需要重新登录。" },
        "removeRoute": { "title": "移除 Provider", "confirmLabel": "移除 Provider", "factProvider": "Provider", "factEffect": "影响", "effectValue": "这个 Provider 与它整份模型菜单都会被移除；要还原就得重新添加一次。" },
        "consumeReset": { "title": "使用一个 Reset", "confirmLabel": "使用 Reset", "factAccount": "账号", "factEffect": "影响", "effectValue": "这会消耗一笔 Reset 额度，且无法恢复。" }
      },
      "chatgpt": { "title": "ChatGPT 账号", "description": "选择官方模型使用的账号。已发送的请求继续使用原账号；切换成功后创建的新请求使用新账号。Token 通常会自动更新，不需要重新登录。" },
      "pool": { "strategyLabel": "分配策略", "strategyRank": "按顺序", "strategyBalanced": "智能均衡", "balancedHint": "以数小时为尺度修正累计用量差距，兼顾周与 5 小时上限；缓存热的对话优先留在原账号，只有平衡收益大于重发成本，或缓存转冷且值得移动时才换账号。", "lastSelected": "最近选取：{{account}}。不同对话可能同时使用不同账号。", "selectedLast": "最近选取", "title": "额度池", "onHint": "池里的账号会自动接手；每个账号可以保留一段每周额度。", "offHint": "关闭时维持手动切换，新请求使用你选定的账号。", "rules": "判定规则", "rulesTitle": "额度池判定规则", "rankHint": "左边的编号就是顺序，用 ▲▼ 调整。", "availableThisWeek": "这周还可以自动取用", "availablePercent": "池内这周还可以自动取用 {{value}}%", "stalled": "目前没有通过自动额度判断的账号；发送时仍会尝试有效账号。", "empty": "池是空的。从下面的账号点「加入池」才会开始自动轮替。", "next": "下一个", "standby": "待命", "outside": "未加入池", "pause": "暂停", "resume": "恢复", "add": "加入池", "remove": "移出池", "moveUp": "往前一个顺位", "moveDown": "往后一个顺位", "burnable": "可用 {{value}}%", "atGate": "已到门槛", "gateRead": "门槛 {{floor}}%", "gateLabel": "{{account}} 的每周门槛", "gateValue": "门槛 {{floor}}%，这周剩 {{left}}%", "saveFailed": "无法保存额度池：{{detail}}", "reason": { "paused": "已暂停", "weeklyGate": "每周窗到门槛", "fiveHour": "5 小时窗用完", "missingQuota": "额度数据不全" }, "rule": { "smart": {"title": "智能均衡与缓存", "body": "以数小时为尺度修正各账号累计用量的差距，并持续考虑 5 小时窗口的消耗上限。按周额度与重置时间计算公平消耗速率，以实测有效 token 速率分配新对话，并立即预留负载。每次请求都比较平衡收益与缓存重发成本；缓存热时优先留在原账号，变冷或压缩后可重新分配，两次移动至少间隔 30 分钟。达到周门槛或 5 小时保留量时立即改用其他可用账号。缓存由上游控制；同分时按顺序，无法识别对话时也按顺序。"}, "gate": { "title": "门槛是保留下限", "body": "每周用量到门槛时就停手，门槛以下的额度留给你自己；设成 100% 就完全不交给自动轮替。" }, "fiveHour": { "title": "5 小时窗口只读", "body": "这是上游限流；归零时暂时轮不到，重置后会自动回来。" }, "order": { "title": "顺序由你决定", "body": "编号就是轮替顺序，用 ▲▼ 调整；暂时用不了的账号会被跳过，其余账号的先后不变。" }, "pause": { "title": "暂停与移出", "body": "暂停会保留设置但暂时不用；移出后自动轮替不会再碰它。" }, "reset": { "title": "不自动花掉 Reset", "body": "额度池不会自动消耗 Reset；手动重置后门槛维持原值。" }, "empty": { "title": "自动轮替无可用账号", "body": "池内账号都受限时，会尝试手动选择的账号，并显示上游返回的额度错误。" } } },
      "oauth": { "code": "授权码", "loginPage": "登录页面", "browserHint": "浏览器已打开，完成授权后这里会自动更新。", "copied": "授权码已复制", "copyFailed": "复制失败，请手动选择授权码", "copy": "复制授权码", "waiting": "等待授权…", "waitingBrowser": "等待浏览器授权", "login": "登录 ChatGPT", "refreshToken": "更新 Token", "logoutAll": "全部登出" },
      "account": { "active": "使用中", "authenticated": "已登录", "current": "当前账号", "useThis": "改用这个" }, "quota": { "failed": "额度查询失败", "loading": "额度查询中", "retry": "重新查询" }, "reset": { "show": "展开每张 Reset 的到期时间", "hide": "收起每张 Reset 的到期时间", "ledgerTitle": "用量上限重设", "noneUsable": "这个账号没有可用的 Reset。", "untitled": "Reset 额度", "spent": "已用掉", "lapsed": "已过期", "noExpiry": "上游没有给到期时间", "failed": "Reset 查询失败", "loading": "Reset 查询中", "use": "使用重置" },
      "grok": { "title": "Grok 账号", "description": "Grok Build 的新请求会使用当前账号。切换立即生效，进行中的请求不会中途更换账号。", "loginStatus": "登录状态", "browserHint": "官方 Grok CLI 已启动登录流程；完成授权后会自动加入账号。", "loginIncomplete": "官方登录流程尚未完成。", "defaultAccount": "Grok CLI 默认账号", "externalCli": "外部 CLI", "managed": "Vellum 管理", "reauthenticate": "重新验证", "refreshModels": "重新探测 Grok 模型", "unlink": "解除关联", "empty": "目前没有可用的 Grok 账号。", "add": "添加 Grok 账号" },
      "opencode": { "title": "OpenCode Zen", "description": "填入 OpenCode Zen API key 连接，Vellum 会接上这个 key 能用的付费 Zen 模型。OpenCode 的免费模型只能在 OpenCode 官方 App 里使用，所以这里不提供。", "descriptionGo": "填入 OpenCode Go API key 连接。OpenCode Go 是另一个端点上独立的小型模型库，不包含 OpenCode Zen 的 GPT／Claude／Gemini 等高阶模型；如果你的 key 属于 Go 订阅，就选这个。", "catalog": "模型库", "catalogZen": "OpenCode Zen", "catalogGo": "OpenCode Go", "catalogHint": "请选择你实际拥有的方案。两者都需要 API key；OpenCode 的免费模型只能在 OpenCode 官方 App 里使用。", "apiKey": "OpenCode Zen API key", "apiKeyPlaceholder": "粘贴 OpenCode Zen API key", "connect": "连接", "connecting": "连接中…", "connected": "已连接" },
      "addProvider": { "title": "加入 Provider", "steps": { "endpoint": "连接端点", "endpointHint": "获取 Provider 提供的模型列表。", "probe": "选择并验证", "probeHint": "先选择要导入的模型，再只针对该模型验证 Codex 协议能力。", "add": "加入", "addHint": "确认结果并加入 Codex 模型菜单。" }, "endpoint": "端点网址", "apiKey": "API key（选填，加密存放）", "apiKeyPlaceholder": "本机或使用账号登录的端点可留空", "startProbe": "获取模型列表", "probing": "正在获取模型列表…", "add": "加入 Provider", "reprobe": "重新开始" },
      "probe": { "reachable": "可以连接", "wire": "API 协议", "modelCount": "探测到 {{count}} 个模型", "modelsMissing": "未探测到，请手动填写", "context": "上下文窗口", "required": "需要填写", "streaming": "流式", "supported": "支持", "unsupported": "不支持", "toolCalling": "Codex 工具协议", "typedToolCalls": "已验证结构化工具调用", "toolCallingUnavailable": "未验证结构化工具调用", "chatOnly": "仅支持对话，无结构化工具调用", "reasoning": "推理内容", "detected": "已探测", "notDetected": "未探测到", "serverResume": "上游记住对话", "remembers": "会记住", "localHistory": "不记住，由 Vellum 补历史", "detectedModels": "探测到的模型", "selectionHint": "只有已勾选并通过验证的模型会加入 Codex 模型菜单。", "verifyToImport": "勾选以验证工具调用", "verificationRequired": "需要进行能力验证", "timeout": "探测超时", "unknown": "未知", "verifyModel": "验证", "verifyingModel": "验证中…",  "quotaWithRetry": "配额限制（HTTP 429 · 请于 {{seconds}} 秒后重试）", "unauthorized": "认证失败（HTTP 401/403）", "protocolError": "协议格式错误", "toolCallMissing": "未生成结构化工具调用", "unsupportedOpenCodeProtocol": "暂不支持 Anthropic／Google 原生协议", "defaultModel": "默认模型", "defaultModelHint": "所有模型都会加入 Codex 菜单；这里只决定 Provider 建立后预先使用哪一个。", "select": "请选择", "wireHint": "这是 Provider 接收请求的 API 协议，不是响应的 JSON 格式。", "manualPlaceholder": "未探测到，请手动填写", "settingsTitle": "端点探测设置", "requestSize": "请求大小", "preferredWire": "优先 API 格式", "preferredWireValue": "先试 Responses，再退回 Chat Completions", "contextSource": "上下文长度来源", "contextSourceValue": "依次使用手动设置、端点回报、模型缓存和 Codex 模型菜单。", "history": "对话历史保存", "historyValue": "上游无法续接会话时，由本机加密保存历史。" },
      "modelCatalog": { "rename": "改名", "renameProvider": "Provider 显示名称", "renameModel": "模型显示名称", "renameHint": "只改显示名称。送给 Provider 的仍是上游 id，Codex 既有的路由也不受影响。", "allowPrivateNetworkHttp": "允许明文 HTTP 连到私有网络", "allowPrivateNetworkHttpHint": "给局域网或 Tailscale 之类的地址用的：默认拒绝明文 HTTP 连到非本机端点，开启后才能连到私有网络（LAN、CGNAT、Tailscale）地址；仍然拒绝连到公网。", "renameModelPlaceholder": "留空就显示上游 id", "renameSave": "保存", "renameCancel": "取消", "deprecated": "已下架", "vision": "图片", "visionOn": "这个模型可接受图片输入", "visionOff": "这个模型只支持文字；勾选后 Codex 才会允许附图", "visionHint": "图片支持无法可靠探测——纯文字的端点收到图片也会返回 200，然后让模型自己编答案。请按模型实际支持的能力勾选。", "tokenUnit": "token", "effort": "推理强度", "responses": "Responses", "chat": "Chat Completions", "title": "模型菜单", "hint": "已勾选的模型会加入 Codex 模型菜单。", "empty": "还没有 Provider。用上面的流程加入第一家。", "countSelected": "{{selected}} / {{total}} 个", "count": "{{count}} 个", "unknownWindow": "窗口未知", "reasoning": "推理", "noReasoning": "无推理", "auto": "自动", "capabilityMissing": "尚未获取该 Provider 的模型能力数据。", "recent": "最近使用", "reprobe": "重新探测能力", "reprobeInProgress": "正在验证 {{count}} 个已选模型…", "reprobeSummary": "已验证 {{succeeded}}/{{targeted}} 个已选模型", "reprobeSummaryWithFailures": "已验证 {{succeeded}}/{{targeted}} 个已选模型，{{failed}} 个失败", "effortNotProbed": "尚未探测", "effortUnverified": "无法验证", "effortReasonIgnored": "Provider 对刻意发送的无效推理强度也返回成功，因此无法证明 low／medium／high 等层级确实生效。重复探测通常不会改变结果。", "effortReasonQuota": "推理强度探测受到 Provider 配额或账号权限限制{{detail}}", "effortReasonProvider": "推理强度探测期间发生 Provider 错误、超时或响应不完整{{detail}}", "effortReasonUnknown": "这次推理强度探测没有取得足以判断支持层级的证据{{detail}}", "retryEffortProbe": "重试推理强度探测", "footerNote": "启用和停用会立即保存，但需要重启 Proxy 才会生效；模型菜单要等重启 Codex 后才会被重新读取。在两者完成前，状态会显示为“待生效”。", "windowEdit": "设置最大上下文长度", "windowHint": "设置这个模型的最大上下文长度", "windowAuto": "自动", "windowManual": "这是你手动设置的值；清空后会改回探测到的值。", "windowUnavailable": "这个模型还没进 Codex 菜单，没有可设置的地方。", "windowInvalid": "最大上下文长度要填大于 0 的数字，留空则改回自动。", "windowSaveFailed": "无法保存最大上下文长度：{{detail}}" }
    }
  },
  "log": {
    "title": "记录",
    "activityTitle": "Token 活动",
    "loading": "正在读取记录…",
    "heading": "Token 用量与请求记录",
    "days_one": "{{count}} 天",
    "days_other": "{{count}} 天",
    "boot_one": "已启动 {{count}} 次 · PID {{pid}} · 上次启动 {{time}}",
    "boot_other": "已启动 {{count}} 次 · PID {{pid}} · 上次启动 {{time}}",
    "bootFirst": "首次启动 · PID {{pid}}",
    "stats": {
      "total": "累计 Token 数",
      "peak": "Token 峰值",
      "longestRequest": "最长请求时间",
      "currentStreak": "当前连续记录",
      "longestStreak": "最长连续记录"
    },
    "providers": {
      "title": "各 Provider 累计 Token 数",
      "note": "OpenAI 对齐 Codex 个人档案；第三方按上游返回的 input + output 计算",
      "others": "其他 Provider", "fromProfile": "取自 Codex 个人档案", "segmentAria": "{{provider}}：占累计 Token 的 {{percent}}，{{value}}", "accountCount_one": "（{{count}} 个账号）",
      "accountCount_other": "（{{count}} 个账号）"
    },
    "tokens": "{{value}} Token",
    "requests": {
      "title": "请求明细",
      "note": "只显示最近 {{count}} 条",
      "empty": "还没有请求记录。Codex 发送第一个请求后会显示在这里。",
      "filterEmpty": "目前的筛选条件没有符合的请求。",
      "filter": { "statusAll": "全部", "statusFailed": "只看失败", "providerAll": "全部 Provider" },
      "cached": "缓存 {{percent}}%",
      "connection": "conn {{id}}",
      "streamQualityTitle": "流式品质：{{quality}}",
      "streamQuality": {
        "incremental": "增量",
        "end_flush": "结束时一次性输出",
        "buffered": "缓冲",
        "no_delta": "无增量"
      },
      "subagentChildren_one": "{{count}} 个子代理",
      "subagentChildren_other": "{{count}} 个子代理",
      "subagentChildrenTitle_one": "定位 {{count}} 个已派生的子代理运行",
      "subagentChildrenTitle_other": "定位 {{count}} 个已派生的子代理运行"
    },
    "systemEvents": { "title": "系统事件" },
    "compaction": {
      "title": "压缩",
      "note": "自动压缩判定，与请求行分开显示",
      "empty": "还没有压缩事件。",
      "tokens": "{{before}} → {{after}}",
      "items": "条目 {{before}} → {{after}}",
      "threshold": "阈值 {{percent}}%",
      "window": "{{active}} / {{window}} 上下文",
      "checkpoint": "checkpoint {{id}}（第 {{generation}} 代）",
      "noCheckpoint": "无持久化 checkpoint（stateless）"
    },
    "subagent": {
      "title": "子代理",
      "note": "每行一个子代理运行 —— 展开查看 requested → child → completed 的时间线",
      "empty": "还没有子代理运行记录。",
      "summary": { "label": "子代理运行摘要", "total": "共 {{count}} 个", "completed": "完成 {{count}}", "active": "运行中 {{count}}", "attention": "需注意 {{count}}" },
      "call": "call {{id}}",
      "child": "child {{id}}",
      "parent": "父级 {{id}}",
      "locateParent": "定位父级请求（{{id}}）",
      "locateChild": "定位子级请求（{{id}}）",
      "requestedAt": "请求 {{time}}",
      "completedAt": "结束 {{time}}",
      "linkLabel": "关联：{{value}}",
      "outcome": "结果：{{value}}",
      "error": "错误：{{value}}",
      "unknownModel": "未知模型",
      "state": {
        "requested": "已请求",
        "running": "执行中",
        "completed": "已完成",
        "failed": "失败",
        "cancelled": "已取消",
        "ambiguous": "无法确认",
        "unlinked": "未关联"
      },
      "link": {
        "exact": "精确关联",
        "heuristic": "推测关联",
        "unlinked": "未关联"
      },
      "timeline": {
        "requested": "已请求",
        "child": "子请求",
        "completed": "已完成",
        "pending": "等待中",
        "noChildLink": "找不到对应子请求"
      }
    },
    "invokes": {
      "title": "桌面调用",
      "note": "最近 {{count}} 次 Tauri invoke —— 成功与失败",
      "empty": "此会话尚未记录桌面调用。",
      "ok": "ok",
      "error": "error"
    },
    "errors": {
      "partialRefresh": "部分数据更新失败：{{detail}}"
    }
  },
  "onboarding": {
    "acts": { "what": "认识", "connect": "连接", "features": "功能", "launch": "启动" },
    "folio": { "1": "一", "2": "二", "3": "三", "4": "四" },
    "ui": { "providerSeparator": "、", "back": "回上一幕", "skipHint": "可以先不连接任何 Provider，之后在“模型”页添加。", "skip": "先跳过", "continue": "继续", "enter": "进入 Vellum", "enterWithoutProxy": "暂不启动，直接进入", "start": "开始", "skipSetup": "我已设置过，直接进入", "unwritten": "第 {{step}} 幕，尚未进行", "visited": "（已读过，可返回）", "login": "登录", "collapse": "收起", "fillEndpoint": "填写端点", "connected": "已连接", "unavailable": "不可用", "waitingAuth": "等待授权", "notConnected": "未连接", "waitingAuthEllipsis": "等待授权…", "addAnother": "再连接一个", "enterCode": "在浏览器输入此代码", "providerType": "Provider 类型", "customEndpoint": "自定义 API 端点", "opencodeHint": "OpenCode Zen 使用官方固定端点。只需输入 API key，Vellum 会获取并验证兼容模型。", "opencodeApiKey": "OpenCode Zen API key", "opencodeApiKeyPlaceholder": "粘贴 OpenCode Zen API key", "displayName": "显示名称", "displayNamePlaceholder": "例如 自建 vLLM", "endpoint": "端点", "optionalPlaceholder": "不需要则留空", "endpointHint": "留空表示不验证此端点。", "probing": "探测中…", "probeAndAdd": "探测并添加", "notConnectedYet": "尚未连接" },
    "overture": { "lead": "刮掉，重写。", "history": "中世纪的犊皮纸很昂贵，写满后会刮掉重写，而没有刮干净的旧字迹会从底下透出来。", "mission": "这个程序做的也是同一件事：上下文满了不截断，重写一次，保留重要内容。", "subtitle": "只运行在你电脑上的 Codex 代理 · 接下来的四幕都写在这张纸上" },
    "what": { "axisTargets": "ChatGPT ／ Grok ／ 自定义", "title": "它站在中间", "lead": "Codex 照常访问原本的端点。Vellum 在中间把请求转给你选择的 Provider——换 Provider、换模型、调整上下文，都不必修改 Codex 配置文件。", "axisAria": "Codex CLI 经由本机 Vellum Proxy 连接 ChatGPT、Grok 或自定义端点", "client": "你正在使用", "local": "本机 · 不外送", "answering": "实际回答的", "noConfigTitle": "不修改配置", "noConfigBody": "启动时接管 Codex 端点，停止时原样恢复。不需要手动修改，也不会留下半成品设置。", "noTruncateTitle": "不做硬性截断", "noTruncateBody": "接近门槛时，会先把对话整理成包含目标、已完成事项和下一步的检查点，再继续往下走，而不是删掉前面的历史。", "privacy": "全部运行在这台电脑上。Vellum 没有服务器，你的对话不会经过我们；凭证会加密保存在本机。" },
    "connect": { "title": "连接一家 Provider", "lead": "一家就够开始。之后可以再加，也可以同时开着好几家——不同会话走不同 Provider，额度快用完的那家会先被看见。", "chatgptClaim": "使用现有订阅额度", "chatgptDetail": "使用官方设备码登录，不需要 API key。订阅中的 Reset 额度也会带入，之后可在“模型”页使用。", "grokClaim": "使用官方 CLI 登录流程", "grokDetail": "需要在本机安装 Grok CLI。登录后可以连接多个账号并分别统计额度。", "grokUnavailable": "尚未安装 Grok CLI，或目前无法检测。", "customName": "自定义端点", "customClaim": "任何 OpenAI 兼容服务", "customDetail": "填写端点和 API key，Vellum 会自动探测模型和上下文长度。自建、代理、第三方服务都使用此路径。", "codexToolProtocolUnavailable": "端点可以连接，但没有模型返回 Codex 可执行的结构化工具调用。请先在 vLLM、Ollama 或 llama.cpp 启用工具调用协议。", "credentialNote": "凭证使用系统密钥链加密保存在本机，不会写入 Codex 配置或日志。" },
    "features": { "title": "这些功能已经可用", "lead": "无需额外设置即可生效。这一幕只告诉你功能在哪里，以及之后去哪里修改。", "resetTerm": "Reset 额度\n直接在这里使用", "modelsPage": "模型", "resetBody": "ChatGPT 账号的 Reset 额度显示在账号行，使用一笔后立即刷新。", "sessionTerm": "每个窗口\n独立计算", "todayPage": "现状", "sessionBody": "每个 Codex 窗口都有自己的对话和上下文窗口。现状页会优先显示最接近压缩门槛的窗口，而不是平均成一个数字。" },
    "launch": { "title": "把 Codex 接过来", "runningTitle": "正在使用 Vellum", "lead": "启动后 Vellum 会接管 Codex 端点设置，停止时原样恢复。此操作可随时撤回。", "runningLead": "端点已接管，请求会转发到已连接的 Provider。停止后恢复安装 Vellum 之前的设置。", "startProxy": "启动 Proxy", "noProviderHint": "还没有连接任何一家——可以先启动，但连接之后才会有模型回答。", "connectedProviders": "已连接的 Provider", "howToStart": "如何开始", "howToStartValue": "打开新的 Codex 窗口。已有窗口需要重启才能使用 Vellum。", "howToStop": "如何停止", "howToStopValue": "在“现状”页点击“停止 Proxy 并恢复 Codex”", }
  }
};

export default zhCN;
