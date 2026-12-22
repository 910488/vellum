import type { ResourceTree } from "../resources";

const en: ResourceTree = {
  "requestErrors": {"quota": "Quota is exhausted or requests are rate limited.", "auth": "Sign-in was rejected. Sign in again.", "cancelled": "The request was cancelled or its connection closed.", "protocol": "The upstream response could not be read.", "rejected": "The upstream rejected the request.", "unavailable": "The upstream service is temporarily unavailable.", "other": "The request failed. Check the technical details.", "retryAfter": "Wait at least {{time}} before retrying.", "retries": "Already retried {{count}} times.", "reasons": {"unsupported": "A request option is not supported.", "tools": "A tool definition does not match the required format.", "continuation": "The previous response is unavailable.", "context": "The conversation exceeds the context limit.", "policy": "The content was refused by the upstream policy."}},
  "quotaActions": {"resetCount": "Resets: {{count}}", "resetHint": "Show available reset credits. Opening the list does not spend a credit.", "fiveHourHint": "Toggle automatic management of the 5-hour window. It does not spend a reset credit."},
  "tabPolish": {
    "details": "Details",
    "loginExpired": "The sign-in has expired. Sign in again.",
    "rateLimited": "Grok is temporarily rate limited (429) and will retry automatically.",
    "genericError": "The operation did not finish. Check the details and retry.",
    "settingsTitle": "Settings",
    "settingsIndex": "Settings sections",
    "groups": {
      "general": "General and display",
      "network": "Connections and network",
      "diagnostics": "Diagnostics and recovery"
    },
    "logLead": "View usage trends, request results and execution history.",
    "time": {
      "hoursMinutes": "{{hours}} h {{minutes}} min",
      "minutesSeconds": "{{minutes}} min {{seconds}} s",
      "seconds": "{{seconds}} s"
    },
    "headers": {
      "time": "Time",
      "model": "Provider / model",
      "tokens": "Input → output",
      "cache": "Cache",
      "duration": "Duration",
      "status": "Result"
    },
    "moreActions": "More account actions",
    "fiveHourOn": "5-hour window auto reset: On",
    "fiveHourOff": "5-hour window auto reset: Off",
    "domainRules": "{{count}} domain access rules",
    "allowed": "Allowed: {{domains}}",
    "blocked": "Blocked: {{domains}}",
    "anyDomain": "All domains",
    "noBlocked": "None",
    "technical": "Technical details",
  },
  "common": { "expiresAt": "Expires {{month}}/{{day}} {{time}} ({{zone}})", "expiredAlready": "Expired", "expiresInMinutes": "{{value}} min left", "expiresInHours": "{{value}} h left", "expiresInDays": "{{value}} d left","emDash": "—", "none": "—", "listSeparator": "; ", "itemSeparator": ", ", "loading": "Loading…", "processing": "Processing…", "refreshing": "Refreshing…", "refresh": "Refresh", "save": "Save", "cancel": "Cancel", "close": "Close", "remove": "Remove", "enabled": "Enabled", "disabled": "Disabled", "yes": "Yes", "no": "No", "provider": "Provider", "model": "Model", "justNow": "Just now", "minutesAgo": "{{count}} min ago", "hoursAgo": "{{count}} h ago", "daysAgo": "{{count}} d ago", "resetAt": "Resets {{month}}/{{day}} {{time}}", "previousPage": "Previous page", "nextPage": "Next page", "pageOf": "Page {{page}} / {{total}}", "shortcutTitle": "{{label}} (Ctrl+{{n}})", "statusUpdateFailed": "Status update failed: {{detail}}", "visible": "Visible", "hidden": "Hidden", "totalItems_one": "{{count}} item", "totalItems_other": "{{count}} items", "itemsNeedAttention_one": "item needs attention", "itemsNeedAttention_other": "items need attention", "notice": {"info": "Note", "warn": "Heads up", "error": "Failed"},},
  "navigation": {
    "mainAria": "Main navigation",
    "today": {
      "label": "Today",
      "title": "Today",
      "blurb": "Proxy, Provider, and quota status"
    },
    "models": {
      "label": "Models",
      "title": "Models",
      "blurb": "Providers and Codex model catalog"
    },
    "log": {
      "label": "Log",
      "title": "Log",
      "blurb": "Token stats and request log"
    },
    "updates": {
      "label": "Updates",
      "blurb": "Check, download and install updates"
    },
    "settings": {
      "label": "Settings",
      "title": "Settings",
      "blurb": "Display, network and diagnostics"
    }
  },
  "status": {
    "live": "Live",
    "pending": "Pending",
    "off": "Off",
    "reading": "Loading…",
    "proxyStopped": "Proxy is stopped",
    "codexNotManaged": "Codex is not pointed at Vellum",
    "lastSuccessfulRequest": "Last successful request",
    "defaultRoute": "Default route",
    "noProviderYet": "No provider yet",
    "quotaRemaining": "Quota left {{percent}}%",
    "restartCodexRequired": "Codex restart required",
    "restartReasonBridge": "The connection between Codex and Vellum needs a Codex restart",
    "updateAvailable": "Update available",
    "updateWaitingRestart": "Update downloaded, apply on next start",
    "updateFailed": "Update failed or rolled back",
    "remedy": {
      "startProxy": "Takes effect after starting Proxy",
      "restartProxy": "Takes effect after restarting Proxy",
      "restartCodex": "Appears in the model catalog after restarting Codex"
    }
  },
  "vocabulary": {
    "quotaUnavailable": "This endpoint does not provide quota lookup",
    "source": {
      "override": "Your manual value",
      "modelCache": "Provider model cache",
      "catalog": "Codex model catalog",
      "fallback": "Fallback value"
    }
  },
  "quota": {
    "lunaReserve": "Luna Reserve",
    "period": {
      "week": "Weekly quota",
      "month": "Monthly quota",
      "hours_one": "{{count}}-hour quota",
      "hours_other": "{{count}}-hour quota",
      "days_one": "{{count}}-day quota",
      "days_other": "{{count}}-day quota",
      "unspecified": "Usage quota"
    },
    "remainingLabel": "{{period}} remaining {{remaining}}%"
  },
  "heatmap": {
    "tokens": "{{value}} tokens",
    "gridAria": "Token usage heatmap · {{mode}}",
    "mode": {
      "daily": "Daily",
      "weekly": "Weekly",
      "cumulative": "Cumulative"
    },
    "monthLabel": "{{month}}",
    "aria": "Usage heatmap",
  },
  "runtime": {"notice": {"codexConfigStillPointedAtVellum": "Codex is still pointed at Vellum from the last session. Start the Proxy, then restart the Codex App to carry on.", "codexRunning": "Codex is running; restart it to load the Proxy and the model catalog", "proxyStoppedCodexRestartRequired": "The Proxy stopped and restored its settings; restart Codex to leave the old Proxy/Bridge connection", "codexRestartDetected": "Codex restart detected; the Proxy and model catalog are loaded", "routesAndCatalogUpdated": "Provider settings and the model catalog changed; restart the Vellum Proxy and Codex to apply them", "catalogRestored": "The model catalog was rolled back; Codex needs a restart", "catalogUpdated": "The model catalog was updated", "enhancedBridgeLost": "Codex lost its connection to Vellum and cannot send messages. Restart Codex to bring it back.", "enhancedDesktopRuntimeChanged": "Codex connection settings changed; restart Codex to apply them", "enhancedLaunchCoreRepaired": "Codex Desktop updated its core. Vellum restarted the Proxy and prepared the new launch; restart Codex (previous launch {{launchId}}).", "enhancedLaunchCoreRepairFailed": "Vellum could not restart the Proxy after Codex Desktop updated: {{reason}}. Restart the Proxy, then restart Codex.", "officialAccountSwitchNativePlane": "Switching accounts in Vellum does not change the account Codex Desktop is signed in to", "enhancedDesktopBridgeReady": "Codex restarted and is connected to Vellum (launch {{launchId}})", "enhancedDesktopBridgeFailed": "Codex restarted but could not connect to Vellum: {{reason}}", "enhancedDesktopRuntimeNotArmed": "The Proxy started, but the connection between Codex and Vellum could not be prepared. Reason: {{detail}}", "enhancedDesktopBridgeNotObserved": "Codex was reopened, but it has not connected to Vellum (launch {{launchId}})", "routeHotSwapped": "The route was hot-swapped", "slotSwitched": "{{slot}} switched to {{model}}", "restartSucceeded": "Codex restarted safely; the new runtime settings are loaded", "restartNotDetected": "The launch request was sent, but Codex was not detected within 5 seconds; open it manually", "restartProcessCloseTimedOut": "Codex did not fully close within {{seconds}} seconds; the restart was cancelled. Choosing ‘Restart anyway’ forcibly ends Codex and may lose content not yet written to disk.", "restartProcessStillRunning": "Codex has not fully exited (stop exit {{exitCode}}); the restart was cancelled. Restarting anyway forcibly ends Codex and may lose content not yet written to disk.", "restartBlockedByActiveRequests_one": "{{count}} request is still running", "restartBlockedByActiveRequests_other": "{{count}} requests are still running", "restartBlockedByCodexTurn_one": "Codex Desktop has {{count}} conversation still running; restarting now loses whatever it has not written to disk yet", "restartBlockedByCodexTurn_other": "Codex Desktop has {{count}} conversations still running; restarting now loses whatever they have not written to disk yet", "restartBlockedByLifecycle": "The Proxy is starting, stopping or changing settings; try again in a moment", "restartTimedOut": "The restart did not finish within 3 minutes and was abandoned; new requests are accepted again", "restartExecutableMissing": "No verifiable Codex App executable was found", "restartExecutableInvalid": "The Codex App executable is missing or is not an absolute path", "restartUnavailableInPreview": "The browser preview does not restart Codex", "usageOAuthNotConfigured": "OpenAI OAuth is not configured in Vellum; OpenAI totals are estimated from the Proxy log", "usageProfileUnavailable_one": "Codex token stats for {{count}} OpenAI OAuth account are temporarily unavailable", "usageProfileUnavailable_other": "Codex token stats for {{count}} OpenAI OAuth accounts are temporarily unavailable", "webSearchDisabledMissingBraveKey": "Third-party web search was turned off because no Brave Search API key is configured. Add a key in Settings to turn it back on."},},
  "settings": {
    "language": {
      "title": "Language",
      "blurb": "Choose the UI language. Follow system tracks the OS language.",
      "option": {
        "system": "Follow system",
        "zh-TW": "繁體中文",
        "zh-CN": "简体中文",
        "en": "English",
        "ja": "日本語"
      },
    },
    "theme": {
      "title": "Appearance",
      "blurb": "Light or dark. Follow system tracks the OS setting.",
      "option": {
        "system": "Follow system",
        "light": "Light",
        "dark": "Dark"
      }
    },
    "page": { "saved": "Saved",
      "webSearch": { "title": "Web search", "toggle": "Enable web search for third-party Providers", "description": "When enabled, non-official Providers can use the Codex web search tool and queries are answered by Brave Search. When disabled, Vellum removes the tool before forwarding each request. OpenAI official Providers continue to use native search and are unaffected by this setting.", "braveKey": "Brave Search API key", "braveKeySaved": "Configured; enter a new key to update it", "braveKeyPlaceholder": "Enter a Brave Search API key", "braveKeyHint": "The API key is stored locally in encrypted form, is not written to the general settings file, and is never provided to the model.", "reach": "Web access scope", "reachOption": { "indexed": "Indexed results only", "live": "Allow public page retrieval" }, "reachHint": { "indexed": "The model receives only the titles and snippets returned by the search backend; source pages are not retrieved.", "live": "The model may retrieve public HTTP(S) pages from search results. Localhost, private-network, and cloud-metadata addresses are blocked." }, "probe": "Search connection test", "probeAction": "Run test", "probing": "Testing…", "probeHint": "Sends a minimal query to verify Brave Search connectivity and response status.", "probeOk": "Brave Search returned {{count}} results", "probeEmpty": "Brave Search is reachable but returned no search results", "probedAt": "tested {{when}}", "needsBraveKey": "Web search is enabled but no Brave Search API key is configured; queries will fail until you add one.", "domainAllow": "Allow list", "domainBlock": "Block list", "domainHint": "Enter one domain per line. Leave both lists empty to allow all domains. When an allow list is configured, only matching domains are retained in search results." },
      "dashboard": { "title": "Dashboard Provider display", "note": "{{count}} selected. This affects only the Today page and does not enable or disable Providers.", "disabledVisible": "Show (disabled)" },
      "restore": { "title": "Restore original Codex settings", "description": "Remove Vellum's proxy URL, boundary key, and model catalog entries, and restore the original default Provider. A proxy-free Provider that connects directly to OpenAI remains so existing Vellum chats can still open in native Codex. Login credentials, chats, project groups, and workspace data are untouched.", "action": "Restore original Codex settings", "cleared": "Restored", "result": "Result", "nothingToClear": "Codex has no Vellum-written settings to restore", "preserved": "Unchanged: {{items}}." },
      "updates": {"simple": {"versionLabel": "Current version Vellum {{version}}", "state": {"current": "Up to date", "currentChecked": "Up to date · last checked {{time}}", "checking": "Checking for updates…", "downloading": "Downloading in the background · {{percent}}%", "ready": "Downloaded. It installs when you quit Vellum, or restart now.", "scheduled": "Scheduled: Vellum restarts and updates once {{work}} finish.", "failed": "The update did not finish: {{reason}}", "unsigned": "This build has no update signature, so it cannot update itself. Install the new version by hand once; updates are automatic after that.", "available": "A new version is available.", "scheduledSoon": "Scheduled: running work has finished, so Vellum restarts and updates in a moment.", "installing": "Installing…", "updated": "Updated to {{version}}.",}, "busy": {"turns_one": "{{count}} Codex conversation", "turns_other": "{{count}} Codex conversations", "requests_one": "{{count}} request", "requests_other": "{{count}} requests", "and": " and "}, "action": {"check": "Check for updates", "checking": "Checking…", "cancel": "Cancel download", "restart": "Restart and update now", "unschedule": "Cancel", "retry": "Retry", "downloads": "Open downloads", "notes": "Release notes", "update": "Download and update", "restarting": "Restarting…", "repair": "Reinstall cached update"}, "auto": "Automatic updates", "autoHint": "Downloads new versions in the background and installs them when you quit Vellum. Running conversations are never interrupted.", "early": "Early access", "earlyHint": "Daily builds: fixes arrive sooner, and so can breakage.", "notesTitle": "Release notes", "downloadBytes": "{{downloaded}} MB / {{total}} MB"}, "title": "Software updates", "actionFailed": "Update action failed: {{error}}", "reason": {"githubRateLimited": "GitHub is limiting requests for now; Vellum will try again later.", "unknown": "Unknown reason. Try again later.", "proxyBusy": "A request is still running through the proxy. Try again when it finishes.", "coreBusy": "A Codex task is still running. Try again when it finishes.", "nothingStaged": "There is no downloaded update to install.", "desktopInstallDidNotComplete": "The installer did not finish, so Vellum is still on the previous version. Download the update and try again.", "intelMacUnsupported": "Intel Macs are not supported yet.", "missingAsset": "This release has no installer for this platform.", "desktopInstallIncomplete": "The update was not fully applied: some installed files are missing or do not match this release. Reinstall using the cached setup file; active conversations finish first."},},
      "advanced": { "title": "Restart and model catalog", "activeRequests": "Active requests", "drainTitle": "Stop accepting new requests", "draining": "New requests stopped; waiting for existing requests to finish", "accepting": "Accepting requests normally", "drainHint": "Existing requests are not interrupted. While enabled, Vellum rejects new requests until you resume it manually.", "resume": "Resume accepting requests", "stop": "Stop accepting new requests", "catalogVersion": "Current catalog version", "notCreated": "Not created", "restartTitle": "Restart Codex", "restartHint": "Safely finish existing requests, then restart Codex.", "restartAction": "Restart Codex", "restarting": "Waiting for running requests, closing Codex, then waiting for it to reconnect to Vellum (up to 90 seconds)…", "restartingAction": "Restarting…", "restartAnyway": "Restart anyway", "catalogHistory": "Model catalog history", "rollback": "Rollback", "noVersions": "No rollback versions yet. Each model catalog update creates one.", "restartRequired": "Effective after restart", "applied": "Recent status" },
      "logs": { "title": "Diagnostic logs", "description": "Export the retained Vellum and Proxy text logs as a ZIP. Keys, tokens, and user paths are redacted again; credentials, settings, chat history, and databases are excluded.", "export": "Export all logs as ZIP", "exporting": "Exporting…", "exported": "Exported to {{path}}", "hint": "The ZIP is saved to Downloads and includes a file manifest and truncation record." },
      "app": { "title": "Application controls", "exit": "Exit Vellum", "exitHint": "Exiting stops the Proxy and restores the original Codex connection settings; chats and projects are not affected." },
      "errors": { "partialRefresh": "Some data failed to refresh: {{detail}}", "restore": "Restore failed: {{detail}}", "drain": "Could not update request acceptance: {{detail}}", "restart": "Could not restart Codex: {{detail}}", "rollback": "Could not roll back the model catalog: {{detail}}", "webSearchSave": "Could not save web search settings: {{detail}}", "logExport": "Could not export diagnostic logs: {{detail}}" }
    }
  },
  "today": {
    "title": "Today",
    "loading": "Loading status…",
    "noSuccessfulRequest": "No successful requests yet",
    "addProvider": "Add provider",
    "providerTokens": "Current Provider token total",
    "requests_one": "{{count}} request",
    "requests_other": "{{count}} requests",
    "lastActivity": "Last activity",
    "proxy": {
      "start": "Start Proxy",
      "stopRestore": "Stop Proxy and restore Codex"
    },
    "quota": {
      "tightest": "Provider with the least weekly quota remaining",
      "remaining": "Quota remaining",
      "noData": "No Provider has reported quota yet"
    },
    "context": {
      "nearestThreshold": "Session closest to the compaction threshold",
      "usage": "Context usage",
      "threshold": "Compaction threshold {{percent}}%",
      "compactThreshold": "Compaction threshold",
      "averageTurn": "Average per turn",
      "atRate": "At this rate",
      "trend": "Context usage trend"
    },
    "sessions": {
      "title": "Sessions",
      "count": "{{live}} active / {{total}} total",
      "rest": "Older sessions",
      "untitled": "Untitled session"
    },
    "providers": {
      "title": "Provider status",
      "noModels": "No available models",
      "quotaFailed": "Quota lookup failed",
      "notQueried": "Not checked yet",
      "lastChecked": "checked {{since}}",
      "refreshTitle": "Refresh quota for {{provider}}",
      "querying": "Checking…",
      "refresh": "Refresh",
      "empty": "No Providers are shown. Select them in Settings or add one in Models."
    },
    "health": {
      "title": "Connection quality",
      "connectionReuse": "Connection reuse",
      "reusing_one": "Reusing · {{count}} connection",
      "reusing_other": "Reusing · {{count}} connections",
      "notReusing": "Not reused",
      "firstByte": "Time to first token",
      "reasoning": "Reasoning",
      "history": "History retention",
      "historyValue_one": "{{days}} day · encrypted",
      "historyValue_other": "{{days}} days · encrypted"
    },
    "headroom": {
      "exceeded": "Threshold exceeded; compaction will trigger on the next turn",
      "noEstimate": "Not enough turns to estimate",
      "estimate_one": "Estimated {{count}} turn remaining",
      "estimate_other": "Estimated {{count}} turns remaining"
    },
    "errors": {
      "partialRefresh": "Some data failed to refresh: {{detail}}",
      "quotaRefresh": "Quota lookup failed: {{detail}}",
      "proxyOperation": "Proxy operation failed: {{detail}}"
    }
  },
  "models": {
    "title": "Models",
    "ui": {
      "catalogTitle": "Configure the Codex model catalog", "catalogHint": "Connect an account or a provider, then choose which of its models Codex offers.", "wireUnknown": "Cannot determine automatically; choose one", "customProvider": "Custom provider", "errors": { "partialRefresh": "Some data failed to refresh: {{detail}}", "noReset": "No Reset credits are available.", "resetSuccess": "OpenAI credits were reset.", "resetCompleted": "Reset completed ({{code}}).", "resetFailed": "Reset failed: {{detail}}", "resetLookupFailed": "Reset lookup failed: {{detail}}", "oauthExpired": "The authorization code expired. Sign in again.", "oauthLoginFailed": "ChatGPT sign-in failed: {{detail}}", "oauthSwitchFailed": "Could not switch ChatGPT account: {{detail}}", "oauthRemoveFailed": "Could not remove ChatGPT account: {{detail}}", "oauthRefreshFailed": "Could not refresh ChatGPT sign-in: {{detail}}", "oauthLogoutFailed": "Could not sign out of ChatGPT: {{detail}}", "probeFailed": "Could not probe this endpoint: {{detail}}", "opencodeApiKeyRequired": "Enter an OpenCode Zen API key.", "opencodeConnectFailed": "Could not connect OpenCode Zen: {{detail}}", "modelProbeFailed": "Could not verify {{model}}: {{detail}}", "modelToolProbeFailed": "{{model}} did not return a structured Codex tool call.", "routeRefreshFailed": "Could not refresh Provider status: {{detail}}", "reprobeFailed": "Capability probe failed: {{detail}}", "routeRemoveFailed": "Could not remove Provider: {{detail}}", "providerModelRequired": "Each Provider must keep at least one model.", "catalogRefreshFailed": "Could not update the Codex model catalog: {{detail}}", "wireRequired": "The API protocol could not be detected automatically. Choose Responses API or Chat Completions.", "modelRequired": "No model was detected. Enter a model name manually.", "routeAddFailed": "Could not add Provider: {{detail}}", "grokLoginFailed": "Grok sign-in failed: {{detail}}", "grokStartFailed": "Could not start Grok sign-in: {{detail}}", "grokCancelFailed": "Could not cancel Grok sign-in: {{detail}}", "grokSwitchFailed": "Could not switch Grok account: {{detail}}", "grokRefreshFailed": "Could not refresh Grok account: {{detail}}", "grokRemoveFailed": "Could not remove Grok account: {{detail}}", "detectAttention": "Needs input", "detectFact": "Detected" },
      "confirm": {
        "removeAccount": { "title": "Remove ChatGPT account", "confirmLabel": "Remove account", "factAccount": "Account", "factEffect": "Effect", "effectValue": "Vellum forgets this account's tokens; sign in again to use it here." },
        "logoutAll": { "title": "Sign out of all ChatGPT accounts", "confirmLabel": "Sign out all", "factAccount": "Accounts", "factEffect": "Effect", "accountsValue": "All connected ChatGPT accounts", "effectValue": "Every account is removed from Vellum; each one needs to sign in again." },
        "removeGrokAccount": { "title": "Remove Grok account", "confirmLabel": "Remove account", "factAccount": "Account", "factEffect": "Effect", "effectValue": "Vellum forgets this account's tokens; sign in again to use it here." },
        "removeRoute": { "title": "Remove Provider", "confirmLabel": "Remove Provider", "factProvider": "Provider", "factEffect": "Effect", "effectValue": "This Provider and its whole model catalog are removed; add it again from scratch to bring it back." },
        "consumeReset": { "title": "Use one Reset credit", "confirmLabel": "Use Reset", "factAccount": "Account", "factEffect": "Effect", "effectValue": "This consumes one Reset credit and cannot be undone." }
      },
      "chatgpt": { "title": "ChatGPT accounts", "description": "Choose which account official models use. Sent requests stay on the original account; new requests created after a successful switch use the new account. Tokens refresh automatically when possible; re-login is not normally required." },
      "pool": { "strategyLabel": "Allocation strategy", "strategyRank": "Priority order", "strategyBalanced": "Smart balance", "balancedHint": "Correct accumulated usage differences over hours while respecting weekly and 5-hour limits. Keep warm conversations on their account unless balance benefit exceeds replay cost, or a cold move is worthwhile.", "lastSelected": "Last selected: {{account}}. Different conversations may use different accounts concurrently.", "selectedLast": "Last selected", "title": "Quota pool", "onHint": "Pooled accounts take over automatically; reserve part of each weekly allowance.", "offHint": "Manual selection remains in effect for new requests.", "rules": "Decision rules", "rulesTitle": "Quota pool decision rules", "rankHint": "The numbers are the order; use ▲▼ to adjust it.", "availableThisWeek": "Available to the pool this week", "availablePercent": "{{value}}% available this week", "stalled": "No account passes automatic quota checks; sending still tries a valid account.", "empty": "The pool is empty. Add an account below to begin rotation.", "next": "Next", "standby": "Standby", "outside": "Not in pool", "pause": "Pause", "resume": "Resume", "add": "Add to pool", "remove": "Remove", "moveUp": "Move earlier", "moveDown": "Move later", "burnable": "{{value}}% spendable", "atGate": "At gate", "gateRead": "{{floor}}% gate", "gateLabel": "Weekly gate for {{account}}", "gateValue": "{{floor}}% gate, {{left}}% left", "saveFailed": "Could not save quota pool: {{detail}}", "reason": { "paused": "Paused", "weeklyGate": "At weekly gate", "fiveHour": "5h limit hit", "missingQuota": "No quota data" }, "rule": { "smart": {"title": "Smart balance and cache", "body": "Correct accumulated usage differences over hours, and always consider the 5-hour consumption limit. Use weekly headroom and reset time to compute fair consumption rates. Place new conversations by measured effective-token rates and reserve their load immediately. Each request compares balance benefit with cache replay cost: favor the current account while warm, and reassess after cooling or compaction, with at least 30 minutes between moves. Weekly gates and the 5-hour reserve immediately select another eligible account. Upstream controls caching. Priority breaks ties and handles unidentified conversations."}, "gate": { "title": "The gate is a floor", "body": "Automatic use stops at the weekly gate; the portion below it stays reserved. A 100% gate seals the account." }, "fiveHour": { "title": "The 5-hour window is read-only", "body": "It is an upstream throttle. The account waits when exhausted and returns after reset." }, "order": { "title": "You set the order", "body": "The numbers are the rotation order; adjust them with ▲▼. Accounts that cannot be used right now are skipped without changing the order of the rest." }, "pause": { "title": "Pause or remove", "body": "Pause keeps settings but excludes the account temporarily; remove keeps rotation from using it." }, "reset": { "title": "Reset stays manual", "body": "The pool never consumes a Reset automatically. Manual resets preserve the gate." }, "empty": { "title": "No automatic account", "body": "When every pooled account is limited, Vellum tries the manually selected account and shows any upstream usage-limit error." } } },
      "oauth": { "code": "Authorization code", "loginPage": "Login page", "browserHint": "The browser is open. This page will update after authorization.", "copied": "Authorization code copied", "copyFailed": "Copy failed; select the code manually", "copy": "Copy authorization code", "waiting": "Waiting for authorization…", "waitingBrowser": "Waiting for browser authorization", "login": "Sign in to ChatGPT", "refreshToken": "Refresh token", "logoutAll": "Sign out all" },
      "account": { "active": "Active", "authenticated": "Signed in", "current": "Current account", "useThis": "Use this" },
      "quota": { "failed": "Quota lookup failed", "loading": "Checking quota…", "retry": "Check again" },
      "reset": { "show": "Show expiry dates", "hide": "Hide expiry dates", "ledgerTitle": "Usage limit resets", "noneUsable": "No usable Reset credit on this account.", "untitled": "Reset credit", "spent": "Used", "lapsed": "Expired", "noExpiry": "No expiry date given", "failed": "Reset lookup failed", "loading": "Checking Reset…", "use": "Use reset" },
      "grok": { "title": "Grok accounts", "description": "New Grok Build requests use the current account. Switching is immediate; in-flight requests keep their original account.", "loginStatus": "Login status", "browserHint": "The official Grok CLI login flow is running; the account is added after authorization.", "loginIncomplete": "The official login flow did not finish.", "defaultAccount": "Grok CLI default account", "externalCli": "External CLI", "managed": "Managed by Vellum", "reauthenticate": "Re-authenticate", "refreshModels": "Refresh Grok models", "unlink": "Unlink", "empty": "No Grok accounts are available.", "add": "Add Grok account" },
      "opencode": { "title": "OpenCode Zen", "description": "Connect with an OpenCode Zen API key. Vellum connects the paid Zen models your key can use; OpenCode's free models only work inside OpenCode's own app, so they are not offered here.", "descriptionGo": "Connect with an OpenCode Go API key. OpenCode Go is a separate, smaller catalog behind its own endpoint — it does not include the premium GPT/Claude/Gemini models from OpenCode Zen, so this is the right choice when your key is a Go subscription.", "catalog": "Catalog", "catalogZen": "OpenCode Zen", "catalogGo": "OpenCode Go", "catalogHint": "Pick the plan you actually have. Both need an API key; OpenCode's free models only work inside OpenCode's own app.", "apiKey": "OpenCode Zen API key", "apiKeyPlaceholder": "Paste your OpenCode Zen API key", "connect": "Connect", "connecting": "Connecting…", "connected": "Connected" },
      "addProvider": { "title": "Add a Provider", "steps": { "endpoint": "Connect endpoint", "endpointHint": "Retrieve the Provider model catalog.", "probe": "Select and verify", "probeHint": "Choose a model, then verify only that model's Codex protocol capabilities.", "add": "Add", "addHint": "Confirm the result and add it to the Codex catalog." }, "endpoint": "Endpoint URL", "apiKey": "API key (optional; encrypted)", "apiKeyPlaceholder": "Leave blank for local or account-authenticated endpoints", "startProbe": "Get model list", "probing": "Retrieving model list…", "add": "Add Provider", "reprobe": "Start over" },
      "probe": { "reachable": "Reachable", "wire": "API protocol", "modelCount": "{{count}} models detected", "modelsMissing": "Not detected; enter manually", "context": "Context window", "required": "Required", "streaming": "Streaming", "supported": "Supported", "unsupported": "Not supported", "toolCalling": "Codex tool protocol", "typedToolCalls": "Structured tool calls verified", "toolCallingUnavailable": "Not verified", "chatOnly": "Chat only; no structured tool calls", "reasoning": "Reasoning", "detected": "Detected", "notDetected": "Not detected", "serverResume": "Upstream conversation retention", "remembers": "Retained upstream", "localHistory": "Not retained; Vellum stores history", "detectedModels": "Detected models", "selectionHint": "Only checked and verified models are added to the Codex catalog.", "verifyToImport": "Select to verify tool calling", "verificationRequired": "Capability verification required", "timeout": "Probe timed out", "unknown": "Unknown", "verifyModel": "Verify", "verifyingModel": "Verifying…",  "quotaWithRetry": "Quota limit (HTTP 429 · retry in {{seconds}}s)", "unauthorized": "Authentication failed (HTTP 401/403)", "protocolError": "Protocol format error", "toolCallMissing": "No structured tool call returned", "unsupportedOpenCodeProtocol": "Anthropic/Google-native protocol is not supported yet", "defaultModel": "Default model", "defaultModelHint": "All selected models are added to the Codex catalog; this only selects the initial model for the Provider.", "select": "Select", "wireHint": "This is the API protocol accepted by the Provider, not the response JSON format.", "manualPlaceholder": "Not detected; enter manually", "settingsTitle": "Endpoint probe settings", "requestSize": "Request size", "preferredWire": "Preferred API format", "preferredWireValue": "Try Responses first, then Chat Completions", "contextSource": "Context length source", "contextSourceValue": "Manual value, endpoint metadata, model cache, then Codex catalog", "history": "Conversation history", "historyValue": "If upstream cannot resume sessions, Vellum stores encrypted history." },
      "modelCatalog": { "rename": "Rename", "renameProvider": "Provider display name", "renameModel": "Model display name", "renameHint": "Display only. The upstream id is still what gets sent, and routes Codex already has keep working.", "allowPrivateNetworkHttp": "Allow plaintext HTTP to private networks", "allowPrivateNetworkHttpHint": "For a LAN or Tailscale address: plaintext HTTP to a non-loopback endpoint is refused by default; enabling this allows it to private-network addresses (LAN, CGNAT, Tailscale). Plaintext HTTP to the public internet is still refused.", "renameModelPlaceholder": "Leave empty to show the upstream id", "renameSave": "Save", "renameCancel": "Cancel", "deprecated": "Retired", "vision": "Images", "visionOn": "This model accepts image input", "visionOff": "Text only; tick this before Codex will offer attachments", "visionHint": "Image support cannot be probed reliably — a text-only endpoint still returns 200 for a request carrying an image and lets the model invent an answer. Tick this according to what the model actually supports.", "tokenUnit": "tokens", "effort": "Effort", "responses": "Responses", "chat": "Chat Completions", "title": "Model catalog", "hint": "Checked models will appear in the Codex model catalog.", "empty": "No Providers yet. Add the first one using the form above.", "countSelected": "{{selected}} / {{total}} models", "count": "{{count}} models", "unknownWindow": "Window unknown", "reasoning": "Reasoning", "noReasoning": "No reasoning", "auto": "automatic", "capabilityMissing": "Model capabilities have not been obtained for this Provider.", "recent": "recently used", "reprobe": "Probe capabilities again", "reprobeInProgress": "Verifying {{count}} selected model(s)…", "reprobeSummary": "Verified {{succeeded}}/{{targeted}} selected model(s)", "reprobeSummaryWithFailures": "Verified {{succeeded}}/{{targeted}} selected model(s), {{failed}} failed", "effortNotProbed": "not yet probed", "effortUnverified": "could not verify", "effortReasonIgnored": "The Provider also accepted the deliberately invalid Effort value, so Vellum cannot prove that levels such as low, medium, or high actually take effect. Repeating the same probe is unlikely to change this result.", "effortReasonQuota": "The Effort probe was blocked by Provider quota or account access{{detail}}", "effortReasonProvider": "The Effort probe encountered a Provider error, timeout, or incomplete response{{detail}}", "effortReasonUnknown": "This Effort probe did not produce enough evidence to verify supported levels{{detail}}", "retryEffortProbe": "Retry Effort probe", "footerNote": "Enabling or disabling a Provider is saved immediately but takes effect after restarting the Proxy; the model catalog is re-read after restarting Codex. Until both are complete, the status is shown as pending.", "windowEdit": "Set the maximum context length", "windowHint": "Set the maximum context length for this model", "windowAuto": "automatic", "windowManual": "You set this by hand; clear the field to go back to the detected value.", "windowUnavailable": "This model is not in the Codex catalog yet, so there is nothing to set it on.", "windowInvalid": "The maximum context length must be a number greater than 0, or empty for automatic.", "windowSaveFailed": "Could not save the maximum context length: {{detail}}" }
    }
  },
  "log": {
    "title": "Log",
    "activityTitle": "Token activity",
    "loading": "Loading log…",
    "heading": "Token usage and request log",
    "days_one": "{{count}} day",
    "days_other": "{{count}} days",
    "boot_one": "Launched {{count}} time · PID {{pid}} · last launch {{time}}",
    "boot_other": "Launched {{count}} times · PID {{pid}} · last launch {{time}}",
    "bootFirst": "First launch · PID {{pid}}",
    "stats": {
      "total": "Total tokens",
      "peak": "Token peak",
      "longestRequest": "Longest request",
      "currentStreak": "Current streak",
      "longestStreak": "Longest streak"
    },
    "providers": {
      "title": "Cumulative tokens by Provider",
      "note": "OpenAI follows the Codex profile; third-party totals use upstream input + output",
      "others": "Other Providers", "fromProfile": "from Codex profile", "segmentAria": "{{provider}}: {{percent}} of cumulative tokens, {{value}}", "accountCount_one": "({{count}} account)",
      "accountCount_other": "({{count}} accounts)"
    },
    "tokens": "{{value}} tokens",
    "requests": {
      "title": "Request details",
      "note": "Showing the latest {{count}} entries",
      "empty": "No request log yet. It will appear after Codex sends its first request.",
      "filterEmpty": "No requests match the current filter.",
      "filter": { "statusAll": "All", "statusFailed": "Failed only", "providerAll": "All Providers" },
      "cached": "{{percent}}% cached",
      "connection": "conn {{id}}",
      "streamQualityTitle": "Stream quality: {{quality}}",
      "streamQuality": {
        "incremental": "incremental",
        "end_flush": "end flush",
        "buffered": "buffered",
        "no_delta": "no delta"
      },
      "subagentChildren_one": "{{count}} sub-agent child",
      "subagentChildren_other": "{{count}} sub-agent children",
      "subagentChildrenTitle_one": "Locate the {{count}} spawned sub-agent run",
      "subagentChildrenTitle_other": "Locate the {{count}} spawned sub-agent runs"
    },
    "systemEvents": { "title": "System events" },
    "compaction": {
      "title": "Compaction",
      "note": "Auto-compaction decisions, separate from request rows",
      "empty": "No compaction events yet.",
      "tokens": "{{before}} → {{after}}",
      "items": "items {{before}} → {{after}}",
      "threshold": "threshold {{percent}}%",
      "window": "{{active}} / {{window}} context",
      "checkpoint": "checkpoint {{id}} (gen {{generation}})",
      "noCheckpoint": "no durable checkpoint (stateless)"
    },
    "subagent": {
      "title": "Sub-agents",
      "note": "One row per spawned agent — expand for the requested → child → completed timeline",
      "empty": "No sub-agent runs yet.",
      "summary": { "label": "Sub-agent run summary", "total": "{{count}} total", "completed": "{{count}} completed", "active": "{{count}} active", "attention": "{{count}} need attention" },
      "call": "call {{id}}",
      "child": "child {{id}}",
      "parent": "parent {{id}}",
      "locateParent": "Locate the parent request ({{id}})",
      "locateChild": "Locate the child request ({{id}})",
      "requestedAt": "requested {{time}}",
      "completedAt": "finished {{time}}",
      "linkLabel": "link: {{value}}",
      "outcome": "outcome: {{value}}",
      "error": "error: {{value}}",
      "unknownModel": "unknown model",
      "state": {
        "requested": "Requested",
        "running": "Running",
        "completed": "Completed",
        "failed": "Failed",
        "cancelled": "Cancelled",
        "ambiguous": "Ambiguous",
        "unlinked": "Unlinked"
      },
      "link": {
        "exact": "exact link",
        "heuristic": "heuristic link",
        "unlinked": "no link"
      },
      "timeline": {
        "requested": "requested",
        "child": "child",
        "completed": "completed",
        "pending": "waiting",
        "noChildLink": "no child match"
      }
    },
    "invokes": {
      "title": "Desktop calls",
      "note": "Latest {{count}} Tauri invokes — success and failure",
      "empty": "No desktop calls recorded in this session.",
      "ok": "ok",
      "error": "error"
    },
    "errors": {
      "partialRefresh": "Some data failed to refresh: {{detail}}"
    }
  },
  "onboarding": {
    "acts": { "what": "Overview", "connect": "Connect", "features": "Features", "launch": "Launch" },
    "folio": { "1": "I", "2": "II", "3": "III", "4": "IV" },
    "ui": { "providerSeparator": ", ", "back": "Back", "skipHint": "You can continue without a Provider and add one later from Models.", "skip": "Skip for now", "continue": "Continue", "enter": "Enter Vellum", "enterWithoutProxy": "Enter without starting Proxy", "start": "Start", "skipSetup": "Already configured; enter directly", "unwritten": "Act {{step}}, not started", "visited": "Visited; go back", "login": "Sign in", "collapse": "Collapse", "fillEndpoint": "Enter endpoint", "connected": "Connected", "unavailable": "Unavailable", "waitingAuth": "Waiting for authorization", "notConnected": "Not connected", "waitingAuthEllipsis": "Waiting for authorization…", "addAnother": "Add another", "enterCode": "Enter this code in the browser", "providerType": "Provider type", "customEndpoint": "Custom API endpoint", "opencodeHint": "OpenCode Zen uses its official API endpoint. Enter only your API key; Vellum will discover and verify compatible models.", "opencodeApiKey": "OpenCode Zen API key", "opencodeApiKeyPlaceholder": "Paste your OpenCode Zen API key", "displayName": "Display name", "displayNamePlaceholder": "e.g. self-hosted vLLM", "endpoint": "Endpoint", "optionalPlaceholder": "Leave blank if not needed", "endpointHint": "Blank means this endpoint is not verified.", "probing": "Probing…", "probeAndAdd": "Probe and add", "notConnectedYet": "Not connected yet" },
    "overture": { "lead": "Scraped and rewritten.", "history": "Medieval vellum was too costly to use only once. A filled page had its ink lifted off and was written on again — and the old text never quite disappeared.", "mission": "This app does the same to your context. When the window fills it rewrites rather than truncates, and what mattered is still there.", "subtitle": "A Codex proxy that runs only on your machine · the next four acts are written on this page" },
    "what": { "axisTargets": "ChatGPT / Grok / custom", "title": "It stands in the middle", "lead": "Codex continues to call its original endpoint. Vellum sits in the middle and forwards requests to the Provider you choose—switch Provider, model, or context without editing Codex configuration.", "axisAria": "Codex CLI through the local Vellum Proxy to ChatGPT, Grok, or a custom endpoint", "client": "Your client", "local": "Local · not forwarded", "answering": "Answers from", "noConfigTitle": "No config edits", "noConfigBody": "Vellum takes over the Codex endpoint on start and restores it on stop. No manual edits or half-applied settings.", "noTruncateTitle": "No hard truncation", "noTruncateBody": "Near the threshold, the conversation becomes a checkpoint with the goal, completed work, and exact next step, then continues instead of cutting history.", "privacy": "Everything stays on this machine. Vellum has no server and your conversations do not pass through us; credentials are encrypted locally." },
    "connect": { "title": "Connect a Provider", "lead": "One Provider is enough to start. Add more later or keep several active—different sessions can use different Providers, and the one nearing its quota is visible first.", "chatgptClaim": "Use your existing subscription", "chatgptDetail": "Sign in with the official device-code flow; no API key is needed. Subscription Reset credits are available on the Models page.", "grokClaim": "Use the official CLI login", "grokDetail": "Grok CLI must be installed on this machine. After login, multiple accounts can be linked and their quotas are tracked separately.", "grokUnavailable": "Grok CLI is not installed or could not be detected.", "customName": "Custom endpoint", "customClaim": "Any OpenAI-compatible service", "customDetail": "Enter an endpoint and API key; Vellum detects available models and context length. Self-hosted, proxy, and third-party services use this path.", "codexToolProtocolUnavailable": "The endpoint is reachable, but none of its models returned a typed function call. Configure tool calling in vLLM, Ollama, or llama.cpp before adding it to Codex.", "credentialNote": "Credentials are encrypted with the system keychain and kept locally. They are not written to Codex configuration or logs." },
    "features": { "title": "These are already available", "lead": "Nothing here needs extra setup to take effect. This act shows what is available and where to change it later.", "resetTerm": "Reset credits\nuse them here", "modelsPage": "Models", "resetBody": "ChatGPT Reset credits are shown beside each account. Use one here and the balance is refreshed immediately.", "sessionTerm": "Each window\ntracks itself", "todayPage": "Today", "sessionBody": "Each Codex window has its own conversation and context window. Today shows the session closest to the compaction threshold first; it is not one averaged number." },
    "launch": { "title": "Connect Codex", "runningTitle": "Using Vellum", "lead": "When started, Vellum takes over Codex endpoint settings and restores them unchanged when stopped. The action is reversible.", "runningLead": "The endpoint is managed and requests are forwarded to your connected Providers. Stopping restores the settings from before Vellum was installed.", "startProxy": "Start Proxy", "noProviderHint": "No Provider is connected yet—you can start, but no model will answer until one is connected.", "connectedProviders": "Connected Providers", "howToStart": "How to start", "howToStartValue": "Open a new Codex window. Restart an existing window so it uses Vellum.", "howToStop": "How to stop", "howToStopValue": "Use Stop Proxy and restore Codex on the Today page", }
  }
};

export default en;
