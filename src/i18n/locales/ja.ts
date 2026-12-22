import type { ResourceTree } from "../resources";

const ja: ResourceTree = {
  "requestErrors": {"quota": "利用枠を使い切ったか、リクエストが制限されています。", "auth": "認証が拒否されました。再度ログインしてください。", "cancelled": "リクエストが取り消されたか、接続が終了しました。", "protocol": "上流の応答を読み取れませんでした。", "rejected": "上流がリクエストを拒否しました。", "unavailable": "上流サービスで一時的な障害が発生しています。", "other": "リクエストに失敗しました。技術情報を確認してください。", "retryAfter": "再試行まで少なくとも {{time}} 待ってください。", "retries": "すでに {{count}} 回再試行しました。", "reasons": {"unsupported": "対応していないリクエスト設定があります。", "tools": "ツール定義が必要な形式と一致しません。", "continuation": "前の応答が見つかりません。", "context": "会話がコンテキストの上限を超えています。", "policy": "上流のポリシーにより内容が拒否されました。"}},
  "quotaActions": {"resetCount": "リセット回数：{{count}}", "resetHint": "利用可能なリセット券を表示します。表示だけでは券を消費しません。", "fiveHourHint": "5時間枠の自動管理を切り替えます。リセット券はすぐには消費しません。"},
  "tabPolish": {
    "details": "詳細",
    "loginExpired": "ログインが期限切れです。再度ログインしてください。",
    "rateLimited": "Grok は一時的なレート制限中（429）です。後ほど自動的に再試行します。",
    "genericError": "操作が完了しませんでした。詳細を確認して再試行してください。",
    "settingsTitle": "設定",
    "settingsIndex": "設定の分類",
    "groups": {
      "general": "一般と表示",
      "network": "接続とネットワーク",
      "diagnostics": "診断と復元"
    },
    "logLead": "使用量の推移、リクエストの結果、実行履歴を確認します。",
    "time": {
      "hoursMinutes": "{{hours}} 時間 {{minutes}} 分",
      "minutesSeconds": "{{minutes}} 分 {{seconds}} 秒",
      "seconds": "{{seconds}} 秒"
    },
    "headers": {
      "time": "時刻",
      "model": "プロバイダー／モデル",
      "tokens": "入力 → 出力",
      "cache": "キャッシュ",
      "duration": "所要時間",
      "status": "結果"
    },
    "moreActions": "アカウントのその他の操作",
    "fiveHourOn": "5 時間枠の自動リセット：オン",
    "fiveHourOff": "5 時間枠の自動リセット：オフ",
    "domainRules": "ドメインアクセス規則：{{count}} 件",
    "allowed": "許可：{{domains}}",
    "blocked": "ブロック：{{domains}}",
    "anyDomain": "すべてのドメイン",
    "noBlocked": "なし",
    "technical": "技術情報",
  },
  "common": { "expiresAt": "失効：{{month}}月{{day}}日 {{time}}（{{zone}}）", "expiredAlready": "失効済み", "expiresInMinutes": "残り {{value}} 分", "expiresInHours": "残り {{value}} 時間", "expiresInDays": "残り {{value}} 日","emDash": "—", "none": "—", "listSeparator": "、", "itemSeparator": "、", "loading": "読み込み中…", "processing": "処理中…", "refreshing": "更新中…", "refresh": "更新", "save": "保存", "cancel": "キャンセル", "close": "閉じる", "remove": "削除", "enabled": "有効", "disabled": "無効", "yes": "はい", "no": "いいえ", "provider": "Provider", "model": "モデル", "justNow": "たった今", "minutesAgo": "{{count}} 分前", "hoursAgo": "{{count}} 時間前", "daysAgo": "{{count}} 日前", "resetAt": "{{month}}月{{day}}日 {{time}} にリセット", "previousPage": "前のページ", "nextPage": "次のページ", "pageOf": "{{page}} / {{total}} ページ", "shortcutTitle": "{{label}}（Ctrl+{{n}}）", "statusUpdateFailed": "状態の更新に失敗しました：{{detail}}", "visible": "表示", "hidden": "非表示", "totalItems_one": "全 {{count}} 件", "totalItems_other": "全 {{count}} 件", "itemsNeedAttention_one": "件の対応が必要です", "itemsNeedAttention_other": "件の対応が必要です", "notice": {"info": "補足", "warn": "注意", "error": "失敗"},},
  "navigation": {
    "mainAria": "メインナビゲーション",
    "today": {
      "label": "現況",
      "title": "現況",
      "blurb": "Proxy・Provider・クォータ状態"
    },
    "models": {
      "label": "モデル",
      "title": "モデル",
      "blurb": "Provider と Codex モデルカタログ"
    },
    "log": {
      "label": "ログ",
      "title": "ログ",
      "blurb": "Token 統計とリクエスト履歴"
    },
    "updates": {
      "label": "更新",
      "blurb": "更新の確認・ダウンロード・インストール"
    },
    "settings": {
      "label": "設定",
      "title": "設定",
      "blurb": "表示・ネットワーク・診断の設定"
    }
  },
  "status": {
    "live": "有効",
    "pending": "反映待ち",
    "off": "オフ",
    "reading": "読み込み中…",
    "proxyStopped": "Proxy は停止しています",
    "codexNotManaged": "Codex が Vellum を向いていません",
    "lastSuccessfulRequest": "直近の成功リクエスト",
    "defaultRoute": "既定ルート",
    "noProviderYet": "Provider がまだありません",
    "quotaRemaining": "残りクォータ {{percent}}%",
    "restartCodexRequired": "Codex の再起動が必要です",
    "restartReasonBridge": "Codex と Vellum の接続は、Codex を再起動すると復旧します",
    "updateAvailable": "更新があります",
    "updateWaitingRestart": "ダウンロード済み、次回起動時に適用",
    "updateFailed": "更新に失敗、またはロールバック済み",
    "remedy": {
      "startProxy": "Proxy を起動すると反映されます",
      "restartProxy": "Proxy を再起動すると反映されます",
      "restartCodex": "Codex を再起動するとモデルカタログに表示されます"
    }
  },
  "vocabulary": {
    "quotaUnavailable": "このエンドポイントはクォータ照会を提供しません",
    "source": {
      "override": "手動で入力した値",
      "modelCache": "Provider のモデルキャッシュ",
      "catalog": "Codex モデルカタログ",
      "fallback": "フォールバック値"
    }
  },
  "quota": {
    "lunaReserve": "Luna Reserve",
    "period": {
      "week": "週次クォータ",
      "month": "月次クォータ",
      "hours_one": "{{count}} 時間クォータ",
      "hours_other": "{{count}} 時間クォータ",
      "days_one": "{{count}} 日間クォータ",
      "days_other": "{{count}} 日間クォータ",
      "unspecified": "使用クォータ"
    },
    "remainingLabel": "{{period}} 残り {{remaining}}%"
  },
  "heatmap": {
    "tokens": "{{value}} token",
    "gridAria": "token 使用量ヒートマップ · {{mode}}",
    "mode": {
      "daily": "日次",
      "weekly": "週次",
      "cumulative": "累計"
    },
    "monthLabel": "{{month}}月",
    "aria": "使用量ヒートマップ",
  },
  "runtime": {"notice": {"codexConfigStillPointedAtVellum": "Codex の設定は前回から Vellum を指したままです。Proxy を起動し、Codex App を再起動すると続けて使えます。", "codexRunning": "Codex が実行中です。Proxy とモデルカタログを読み込むには再起動してください", "proxyStoppedCodexRestartRequired": "Proxy を停止し設定を復元しました。古い Proxy／Bridge 接続から離れるには Codex を再起動してください", "codexRestartDetected": "Codex の再起動を検出しました。Proxy とモデルカタログを読み込みました", "routesAndCatalogUpdated": "Provider 設定とモデルカタログを変更しました。Vellum Proxy と Codex の再起動後に反映されます", "catalogRestored": "モデルカタログを復元しました。Codex の再起動が必要です", "catalogUpdated": "モデルカタログを更新しました", "enhancedBridgeLost": "Codex と Vellum の接続が切れ、メッセージを送信できません。Codex を再起動すると復旧します。", "enhancedDesktopRuntimeChanged": "Codex の接続設定を変更しました。Codex を再起動して適用してください", "enhancedLaunchCoreRepaired": "Codex Desktop がコアを更新したため、Vellum が Proxy を自動再起動して新しい起動設定を準備しました。Codex を再起動してください（以前の起動 {{launchId}}）", "enhancedLaunchCoreRepairFailed": "Codex Desktop の更新後に Vellum が Proxy を自動再起動できませんでした：{{reason}}。Proxy を手動で再起動してから Codex を再起動してください。", "officialAccountSwitchNativePlane": "Vellum でアカウントを切り替えても、Codex Desktop 自体のログインは変わりません", "enhancedDesktopBridgeReady": "Codex を再起動し、Vellum に接続しました（起動 {{launchId}}）", "enhancedDesktopBridgeFailed": "Codex を再起動しましたが、Vellum に接続できませんでした：{{reason}}", "enhancedDesktopRuntimeNotArmed": "Proxy は起動しましたが、Codex と Vellum の接続を準備できませんでした。理由：{{detail}}", "enhancedDesktopBridgeNotObserved": "Codex を開き直しましたが、まだ Vellum に接続していません（起動 {{launchId}}）", "routeHotSwapped": "ルートを即時に切り替えました", "slotSwitched": "{{slot}} を {{model}} に切り替えました", "restartSucceeded": "Codex を安全に再起動しました。新しい runtime 設定を読み込みました", "restartNotDetected": "Codex の起動要求を送信しましたが、5 秒以内に App を検出できませんでした。手動で開いてください", "restartProcessCloseTimedOut": "Codex が {{seconds}} 秒以内に完全に終了しなかったため、再起動を中止しました。「それでも再起動」を選ぶと Codex を強制終了するため、まだディスクに書き込まれていない内容が失われる可能性があります。", "restartProcessStillRunning": "Codex が完全に終了していません（終了コード {{exitCode}}）。再起動を中止しました。「それでも再起動」を選ぶと Codex を強制終了するため、まだディスクに書き込まれていない内容が失われる可能性があります。", "restartBlockedByActiveRequests_one": "{{count}} 件のリクエストが実行中です", "restartBlockedByActiveRequests_other": "{{count}} 件のリクエストが実行中です", "restartBlockedByCodexTurn_one": "Codex Desktop で {{count}} 件の会話が進行中です。今再起動すると、まだディスクに書き込まれていない内容が失われます", "restartBlockedByCodexTurn_other": "Codex Desktop で {{count}} 件の会話が進行中です。今再起動すると、まだディスクに書き込まれていない内容が失われます", "restartBlockedByLifecycle": "Proxy の起動・停止または設定変更が進行中です。少し待ってからもう一度お試しください", "restartTimedOut": "再起動が 3 分以内に完了しなかったため中止しました。新しいリクエストの受け付けを再開しています", "restartExecutableMissing": "検証可能な Codex App の実行ファイルが見つかりません", "restartExecutableInvalid": "Codex App の実行ファイルが存在しないか、絶対パスではありません", "restartUnavailableInPreview": "ブラウザープレビューでは Codex を再起動しません", "usageOAuthNotConfigured": "Vellum に OpenAI OAuth が設定されていません。OpenAI の集計は Proxy の記録から推定します", "usageProfileUnavailable_one": "{{count}} 件の OpenAI OAuth アカウントの Codex Token 統計を一時的に取得できません", "usageProfileUnavailable_other": "{{count}} 件の OpenAI OAuth アカウントの Codex Token 統計を一時的に取得できません", "webSearchDisabledMissingBraveKey": "Brave Search の API キーが未設定のため、サードパーティのウェブ検索は無効化されました。設定でキーを追加すると再度有効にできます。"},},
  "settings": {
    "language": {
      "title": "言語",
      "blurb": "UI 言語を選択します。「システムに従う」は OS 言語を追跡します。",
      "option": {
        "system": "システムに従う",
        "zh-TW": "繁體中文",
        "zh-CN": "简体中文",
        "en": "English",
        "ja": "日本語"
      },
    },
    "theme": {
      "title": "外観",
      "blurb": "ライトまたはダーク。「システムに従う」は OS の設定を追跡します。",
      "option": {
        "system": "システムに従う",
        "light": "ライト",
        "dark": "ダーク"
      }
    },
    "page": { "saved": "保存しました",
      "webSearch": { "title": "ウェブ検索", "toggle": "第三者 Provider のウェブ検索を有効化", "description": "有効にすると、公式以外の Provider が Codex のウェブ検索ツールを使用し、クエリは Brave Search が処理します。無効の場合、Vellum は転送前に検索ツールを削除します。OpenAI 公式 Provider はネイティブ検索を継続して使用し、この設定の影響を受けません。", "braveKey": "Brave Search API キー", "braveKeySaved": "設定済み。新しいキーを入力すると更新します", "braveKeyPlaceholder": "Brave Search API キーを入力", "braveKeyHint": "API キーはこの端末に暗号化して保存され、一般設定ファイルには書き込まれず、モデルにも提供されません。", "reach": "ウェブアクセス範囲", "reachOption": { "indexed": "インデックス結果のみ", "live": "公開ページの取得を許可" }, "reachHint": { "indexed": "モデルは検索バックエンドが返すタイトルと抜粋のみを受け取り、元ページは取得しません。", "live": "モデルは検索結果に含まれる公開 HTTP(S) ページを取得できます。ローカル、プライベートネットワーク、クラウドメタデータのアドレスは遮断されます。" }, "probe": "検索接続テスト", "probeAction": "テストを実行", "probing": "テスト中…", "probeHint": "最小クエリを送信し、Brave Search への接続と応答状態を確認します。", "probeOk": "Brave Search が {{count}} 件の結果を返しました", "probeEmpty": "Brave Search への接続は正常ですが、検索結果は返りませんでした", "probedAt": "{{when}}にテスト完了", "needsBraveKey": "ウェブ検索は有効ですが Brave Search API キーが未設定です。キーを追加するまでクエリは失敗します。", "domainAllow": "許可リスト", "domainBlock": "遮断リスト", "domainHint": "1 行に 1 ドメインを入力します。両方のリストが空の場合は制限しません。許可リストを設定すると、一致するドメインのみを検索結果に保持します。" },
      "dashboard": { "title": "ダッシュボードの Provider 表示", "note": "{{count}} 件を選択中。現況ページの表示だけに影響し、Provider の有効化・無効化は行いません。", "disabledVisible": "表示（無効）" },
      "restore": { "title": "Codex の初期設定を復元", "description": "Vellum が Codex に書き込んだ Proxy URL、boundary key、モデルカタログの項目を削除し、元の既定 Provider に戻します。既存の Vellum のチャットをネイティブ Codex で開けるよう、Proxy を介さず OpenAI に直接接続する Provider は残します。ログイン情報、チャット、プロジェクトのグループ、ワークスペースのデータは変更しません。", "action": "Codex の初期設定を復元", "cleared": "復元済み", "result": "結果", "nothingToClear": "Codex に復元対象の Vellum 設定はありません", "preserved": "変更なし：{{items}}。" },
      "updates": {"simple": {"versionLabel": "現在のバージョン Vellum {{version}}", "state": {"current": "最新の状態です", "currentChecked": "最新の状態です · 最終確認 {{time}}", "checking": "アップデートを確認しています…", "downloading": "バックグラウンドでダウンロード中 · {{percent}}%", "ready": "ダウンロード済みです。Vellum の終了時に自動でインストールされます。今すぐ再起動することもできます。", "scheduled": "予約済み：{{work}}が終わると Vellum が自動で再起動して更新します。", "failed": "アップデートが完了しませんでした：{{reason}}", "unsigned": "このビルドには更新署名がないため、自動アップデートできません。新しいバージョンを一度手動でインストールすると、以降は自動で更新されます。", "available": "新しいバージョンがあります。", "scheduledSoon": "予約済み：進行中の作業が終わったので、まもなく Vellum が再起動して更新します。", "installing": "インストール中…", "updated": "{{version}} に更新しました。",}, "busy": {"turns_one": "{{count}} 件の Codex の会話", "turns_other": "{{count}} 件の Codex の会話", "requests_one": "{{count}} 件のリクエスト", "requests_other": "{{count}} 件のリクエスト", "and": "と "}, "action": {"check": "アップデートを確認", "checking": "確認中…", "cancel": "ダウンロードを中止", "restart": "今すぐ再起動して更新", "unschedule": "予約を取り消す", "retry": "再試行", "downloads": "ダウンロードページを開く", "notes": "リリースノート", "update": "ダウンロードして更新", "restarting": "再起動しています…", "repair": "キャッシュ済みの更新で修復"}, "auto": "自動アップデート", "autoHint": "新しいバージョンをバックグラウンドでダウンロードし、Vellum の終了時にインストールします。進行中の会話は中断しません。", "early": "早期アクセス版", "earlyHint": "デイリービルドです。修正が早く届く一方、不安定なこともあります。", "notesTitle": "リリースノート", "downloadBytes": "{{downloaded}} MB / {{total}} MB"}, "title": "ソフトウェア更新", "actionFailed": "更新操作に失敗しました：{{error}}", "reason": {"githubRateLimited": "GitHub が一時的に問い合わせを制限しています。あとで自動的に再試行します。", "unknown": "原因は不明です。しばらくしてから再試行してください。", "proxyBusy": "Proxy で処理中のリクエストがあります。完了してから再度お試しください。", "coreBusy": "実行中の Codex タスクがあります。完了してから再度お試しください。", "nothingStaged": "インストールできるダウンロード済みの更新がありません。", "desktopInstallDidNotComplete": "インストーラーが完了しなかったため、Vellum は以前のバージョンのままです。更新をダウンロードして再度お試しください。", "intelMacUnsupported": "Intel Mac にはまだ対応していません。", "missingAsset": "このリリースには、このプラットフォーム用のインストーラーがありません。", "desktopInstallIncomplete": "更新が完全に適用されていません。インストール済みのファイルが不足しているか、このリリースと一致しません。キャッシュ済みのインストーラーで再インストールしてください。進行中の会話の終了を待ってから実行します。"},},
      "advanced": { "title": "再起動とモデルカタログ", "activeRequests": "実行中のリクエスト", "drainTitle": "新しいリクエストを受け付けない", "draining": "新しいリクエストを停止し、既存の完了を待機中", "accepting": "通常どおりリクエストを受付中", "drainHint": "実行中のリクエストは中断しません。有効中は手動で再開するまで新規リクエストを拒否します。", "resume": "リクエスト受付を再開", "stop": "新しいリクエストを停止", "catalogVersion": "現在のカタログバージョン", "notCreated": "未作成", "restartTitle": "Codex を再起動", "restartHint": "既存リクエストを安全に完了してから Codex を再起動します。", "restartAction": "Codex を再起動", "restarting": "実行中のリクエストを待ち、Codex を終了し、Vellum への再接続を待っています（最大 90 秒）…", "restartingAction": "再起動中…", "restartAnyway": "それでも再起動", "catalogHistory": "モデルカタログの履歴", "rollback": "復元", "noVersions": "復元可能なバージョンはありません。モデルカタログ更新時に自動保存されます。", "restartRequired": "再起動後に有効", "applied": "最近の状態" },
      "logs": { "title": "診断ログ", "description": "Vellum と Proxy が保持するテキストログを ZIP に書き出します。キー、トークン、ユーザーパスは再度マスクされ、認証情報、設定、チャット履歴、データベースは含まれません。", "export": "全ログを ZIP で書き出す", "exporting": "書き出し中…", "exported": "{{path}} に書き出しました", "hint": "ZIP はダウンロードフォルダーに保存され、ファイル一覧と切り詰め記録が含まれます。" },
      "app": { "title": "アプリケーション操作", "exit": "Vellum を終了", "exitHint": "終了すると Proxy を停止して Codex の元の接続設定を復元します。チャットとプロジェクトには影響しません。" },
      "errors": { "partialRefresh": "一部のデータを更新できませんでした：{{detail}}", "restore": "復元に失敗しました：{{detail}}", "drain": "リクエスト受付状態を更新できませんでした：{{detail}}", "restart": "Codex を再起動できませんでした：{{detail}}", "rollback": "モデルカタログを復元できませんでした：{{detail}}", "webSearchSave": "ウェブ検索設定を保存できませんでした：{{detail}}", "logExport": "診断ログを書き出せませんでした：{{detail}}" }
    }
  },
  "today": {
    "title": "現況",
    "loading": "ステータスを読み込み中…",
    "noSuccessfulRequest": "成功したリクエストはまだありません",
    "addProvider": "Provider を追加",
    "providerTokens": "現在の Provider 累計 Token",
    "requests_one": "{{count}} 件のリクエスト",
    "requests_other": "{{count}} 件のリクエスト",
    "lastActivity": "最終アクティビティ",
    "proxy": { "start": "Proxy を起動", "stopRestore": "Proxy を停止して Codex を復元" },
    "quota": {
      "tightest": "週次残量が最も少ない Provider",
      "remaining": "残量",
      "noData": "残量を報告した Provider はありません"
    },
    "context": {
      "nearestThreshold": "圧縮しきい値に最も近いセッション",
      "usage": "コンテキスト使用量",
      "threshold": "圧縮しきい値 {{percent}}%",
      "compactThreshold": "圧縮しきい値",
      "averageTurn": "1ターンあたりの平均",
      "atRate": "このペースでは",
      "trend": "コンテキスト使用量の推移"
    },
    "sessions": { "title": "セッション", "count": "アクティブ {{live}} / 合計 {{total}}", "rest": "それ以前のセッション", "untitled": "無題のセッション" },
    "providers": {
      "title": "Provider ステータス",
      "noModels": "利用可能なモデルがありません",
      "quotaFailed": "残量の取得に失敗しました",
      "notQueried": "未確認",
      "lastChecked": "{{since}}に確認",
      "refreshTitle": "{{provider}} の残量を更新",
      "querying": "確認中…",
      "refresh": "更新",
      "empty": "表示する Provider がありません。設定で選択するか、モデル画面で追加してください。"
    },
    "health": {
      "title": "接続品質",
      "connectionReuse": "接続の再利用",
      "reusing_one": "再利用中 · {{count}} 接続",
      "reusing_other": "再利用中 · {{count}} 接続",
      "notReusing": "再利用なし",
      "firstByte": "最初のトークンまでの時間",
      "reasoning": "推論",
      "history": "履歴保存",
      "historyValue_one": "{{days}} 日 · 暗号化済み",
      "historyValue_other": "{{days}} 日 · 暗号化済み"
    },
    "headroom": {
      "exceeded": "しきい値を超えています。次のターンで圧縮します",
      "noEstimate": "推定に必要なターンがありません",
      "estimate_one": "残り約 {{count}} ターン",
      "estimate_other": "残り約 {{count}} ターン"
    },
    "errors": {
      "partialRefresh": "一部のデータを更新できませんでした：{{detail}}",
      "quotaRefresh": "残量の取得に失敗しました：{{detail}}",
      "proxyOperation": "Proxy 操作に失敗しました：{{detail}}"
    }
  },
  "models": {
    "title": "モデル",
    "ui": {
      "catalogTitle": "Codex モデルカタログを設定", "catalogHint": "アカウントまたは Provider を接続し、そのどのモデルを Codex に出すかを選びます。", "wireUnknown": "自動判定できません。選択してください", "customProvider": "カスタム Provider", "errors": { "partialRefresh": "一部のデータを更新できませんでした：{{detail}}", "noReset": "使用できる Reset クレジットがありません。", "resetSuccess": "OpenAI クレジットをリセットしました。", "resetCompleted": "Reset が完了しました（{{code}}）。", "resetFailed": "Reset に失敗しました：{{detail}}", "resetLookupFailed": "Reset の照会に失敗しました：{{detail}}", "oauthExpired": "認証コードの有効期限が切れています。もう一度サインインしてください。", "oauthLoginFailed": "ChatGPT のサインインに失敗しました：{{detail}}", "oauthSwitchFailed": "ChatGPT アカウントを切り替えられませんでした：{{detail}}", "oauthRemoveFailed": "ChatGPT アカウントを削除できませんでした：{{detail}}", "oauthRefreshFailed": "ChatGPT のサインインを更新できませんでした：{{detail}}", "oauthLogoutFailed": "ChatGPT からサインアウトできませんでした：{{detail}}", "probeFailed": "このエンドポイントを検出できませんでした：{{detail}}", "opencodeApiKeyRequired": "OpenCode Zen API key を入力してください。", "opencodeConnectFailed": "OpenCode Zen に接続できませんでした：{{detail}}", "modelProbeFailed": "{{model}} を検証できませんでした：{{detail}}", "modelToolProbeFailed": "{{model}} は Codex 用の構造化ツール呼び出しを返しませんでした。", "routeRefreshFailed": "Provider の状態を更新できませんでした：{{detail}}", "reprobeFailed": "能力の再検出に失敗しました：{{detail}}", "routeRemoveFailed": "Provider を削除できませんでした：{{detail}}", "providerModelRequired": "各 Provider には少なくとも 1 つのモデルが必要です。", "catalogRefreshFailed": "Codex モデルカタログを更新できませんでした：{{detail}}", "wireRequired": "API プロトコルを自動判定できません。Responses API または Chat Completions を選択してください。", "modelRequired": "モデル名を検出できませんでした。手動で入力してください。", "routeAddFailed": "Provider を追加できませんでした：{{detail}}", "grokLoginFailed": "Grok のサインインに失敗しました：{{detail}}", "grokStartFailed": "Grok のサインインを開始できませんでした：{{detail}}", "grokCancelFailed": "Grok のサインインをキャンセルできませんでした：{{detail}}", "grokSwitchFailed": "Grok アカウントを切り替えられませんでした：{{detail}}", "grokRefreshFailed": "Grok アカウントを更新できませんでした：{{detail}}", "grokRemoveFailed": "Grok アカウントを削除できませんでした：{{detail}}", "detectAttention": "入力が必要", "detectFact": "検出済み" },
      "confirm": {
        "removeAccount": { "title": "ChatGPT アカウントを削除", "confirmLabel": "アカウントを削除", "factAccount": "アカウント", "factEffect": "影響", "effectValue": "Vellum はこのアカウントのトークンを破棄します。再度使うにはサインインし直してください。" },
        "logoutAll": { "title": "すべての ChatGPT アカウントをサインアウト", "confirmLabel": "すべてサインアウト", "factAccount": "アカウント", "factEffect": "影響", "accountsValue": "接続中のすべての ChatGPT アカウント", "effectValue": "すべてのアカウントが Vellum から削除されます。再度サインインが必要です。" },
        "removeGrokAccount": { "title": "Grok アカウントを削除", "confirmLabel": "アカウントを削除", "factAccount": "アカウント", "factEffect": "影響", "effectValue": "Vellum はこのアカウントのトークンを破棄します。再度使うにはサインインし直してください。" },
        "removeRoute": { "title": "Provider を削除", "confirmLabel": "Provider を削除", "factProvider": "Provider", "factEffect": "影響", "effectValue": "この Provider とモデルカタログ全体が削除されます。復元するには最初から追加し直してください。" },
        "consumeReset": { "title": "Reset を 1 回使用", "confirmLabel": "Reset を使用", "factAccount": "アカウント", "factEffect": "影響", "effectValue": "Reset クレジットを 1 回消費し、元に戻せません。" }
      },
      "chatgpt": { "title": "ChatGPT アカウント", "description": "公式モデルで使用するアカウントを選択します。送信済みのリクエストは元のアカウントを使い、切り替え成功後の新しいリクエストは新しいアカウントを使います。Token は通常自動更新され、再ログインは不要です。" },
      "pool": { "strategyLabel": "割り当て方式", "strategyRank": "優先順", "strategyBalanced": "スマート均等配分", "balancedHint": "数時間を目安に累積使用量の差を補正し、週次と5時間枠の上限を考慮します。温かいキャッシュは元のアカウントを優先し、均等化の利益が再送コストを上回るか、冷えた状態で移動する価値がある場合に切り替えます。", "lastSelected": "最後に選択：{{account}}。別の会話は別のアカウントを同時に使う場合があります。", "selectedLast": "最後に選択", "title": "クォータプール", "onHint": "プール内のアカウントが自動で引き受けます。各アカウントの週次枠の一部を予約として残せます。", "offHint": "オフの間は手動選択が続き、新しいリクエストは選択中のアカウントを使います。", "rules": "判定ルール", "rulesTitle": "クォータプールの判定ルール", "rankHint": "数字が順番です。▲▼ で入れ替えられます。", "availableThisWeek": "今週プールに提供できる残量", "availablePercent": "今週は {{value}}% まで利用可能", "stalled": "自動のクォータ判定を通過したアカウントはありません。送信時は有効なアカウントを試します。", "empty": "プールは空です。下のアカウントで「プールに追加」を押すとローテーションが始まります。", "next": "次", "standby": "待機", "outside": "プール外", "pause": "一時停止", "resume": "再開", "add": "プールに追加", "remove": "プールから削除", "moveUp": "順番を上げる", "moveDown": "順番を下げる", "burnable": "{{value}}% まで使用可", "atGate": "ゲートに到達", "gateRead": "ゲート {{floor}}%", "gateLabel": "{{account}} の週次ゲート", "gateValue": "ゲート {{floor}}%、今週の残り {{left}}%", "saveFailed": "クォータプールを保存できませんでした：{{detail}}", "reason": { "paused": "一時停止中", "weeklyGate": "週次ゲート到達", "fiveHour": "5 時間枠切れ", "missingQuota": "クォータ不明" }, "rule": { "smart": {"title": "スマート配分とキャッシュ", "body": "数時間を目安に各アカウントの累積使用量の差を補正し、5時間枠の消費上限を常に考慮します。週次の残量とリセット時刻から公平な消費速度を計算し、実測の有効 token 速度で新しい会話を配分して負荷を直ちに予約します。各リクエストで均衡の利益とキャッシュの再送コストを比較します。キャッシュが温かい間は同じアカウントを優先し、冷却または圧縮後に再評価します。移動間隔は最低 30 分です。週次ゲートや 5 時間枠の予約残量に達すると、利用可能な別アカウントへ直ちに切り替えます。キャッシュは上流が制御し、同点や会話を識別できない場合は優先順を使います。"}, "gate": { "title": "ゲートは下限", "body": "週次ゲートに達した時点で自動利用を止め、ゲートより下の分は予約として残します。100% にするとそのアカウントには一切回しません。" }, "fiveHour": { "title": "5 時間枠は読み取り専用", "body": "これは上流側の制限です。使い切るとそのアカウントは待機し、リセット後に戻ります。" }, "order": { "title": "順番は自分で決める", "body": "数字がローテーションの順番です。▲▼ で調整します。今使えないアカウントは飛ばされ、ほかの順番は変わりません。" }, "pause": { "title": "一時停止と削除", "body": "一時停止は設定を残したまま一時的に外し、削除するとローテーションで使われなくなります。" }, "reset": { "title": "Reset は手動のみ", "body": "プールが Reset を自動で消費することはありません。手動でリセットしてもゲートの値はそのままです。" }, "empty": { "title": "自動切り替え先なし", "body": "プール内の全アカウントが制限された場合、手動で選択したアカウントを試し、上流の利用制限エラーを表示します。" } } },
      "oauth": { "code": "認証コード", "loginPage": "ログインページ", "browserHint": "ブラウザを開きました。認証後にこのページが更新されます。", "copied": "認証コードをコピーしました", "copyFailed": "コピーできませんでした。コードを手動で選択してください", "copy": "認証コードをコピー", "waiting": "認証を待機中…", "waitingBrowser": "ブラウザ認証を待機中", "login": "ChatGPT にログイン", "refreshToken": "Token を更新", "logoutAll": "すべてログアウト" },
      "account": { "active": "使用中", "authenticated": "ログイン済み", "current": "現在のアカウント", "useThis": "これを使用" }, "quota": { "failed": "クォータを取得できません", "loading": "クォータを確認中", "retry": "再確認" }, "reset": { "show": "失効日を表示", "hide": "失効日を隠す", "ledgerTitle": "利用上限のリセット", "noneUsable": "このアカウントに使える Reset はありません。", "untitled": "Reset 枠", "spent": "使用済み", "lapsed": "失効", "noExpiry": "失効日は返ってきていません", "failed": "Reset を確認できません", "loading": "Reset を確認中", "use": "リセットを使う" },
      "grok": { "title": "Grok アカウント", "description": "Grok Build の新規リクエストは現在のアカウントを使用します。切り替えは即時反映され、実行中のリクエストは元のアカウントを使います。", "loginStatus": "ログイン状態", "browserHint": "公式 Grok CLI のログイン処理を開始しました。認証後にアカウントが追加されます。", "loginIncomplete": "公式ログイン処理が完了しませんでした。", "defaultAccount": "Grok CLI の既定アカウント", "externalCli": "外部 CLI", "managed": "Vellum 管理", "reauthenticate": "再認証", "refreshModels": "Grok モデルを再検出", "unlink": "リンク解除", "empty": "利用可能な Grok アカウントはありません。", "add": "Grok アカウントを追加" },
      "opencode": { "title": "OpenCode Zen", "description": "OpenCode Zen の API key で接続します。その key で使える有料の Zen モデルを接続します。OpenCode の無料モデルは OpenCode 公式アプリ内でしか使えないため、ここでは提供しません。", "descriptionGo": "OpenCode Go の API key で接続します。OpenCode Go は別のエンドポイントを持つ独立した小さいカタログで、OpenCode Zen にある GPT/Claude/Gemini などの上位モデルは含まれません。お使いの key が Go プランの場合はこちらを選んでください。", "catalog": "カタログ", "catalogZen": "OpenCode Zen", "catalogGo": "OpenCode Go", "catalogHint": "実際に契約しているプランを選んでください。どちらも API key が必要です。OpenCode の無料モデルは OpenCode 公式アプリ内でしか使えません。", "apiKey": "OpenCode Zen API key", "apiKeyPlaceholder": "OpenCode Zen API key を貼り付け", "connect": "接続", "connecting": "接続中…", "connected": "接続済み" },
      "addProvider": { "title": "Provider を追加", "steps": { "endpoint": "エンドポイントを接続", "endpointHint": "Provider のモデル一覧を取得します。", "probe": "選択して検証", "probeHint": "モデルを選び、そのモデルの Codex プロトコル対応だけを検証します。", "add": "追加", "addHint": "結果を確認して Codex モデルカタログに追加します。" }, "endpoint": "エンドポイント URL", "apiKey": "API key（任意・暗号化保存）", "apiKeyPlaceholder": "ローカルまたはアカウント認証済みのエンドポイントは空欄で可", "startProbe": "モデル一覧を取得", "probing": "モデル一覧を取得中…", "add": "Provider を追加", "reprobe": "やり直す" },
      "probe": { "reachable": "接続可能", "wire": "API プロトコル", "modelCount": "{{count}} 個のモデルを検出", "modelsMissing": "検出できません。入力してください", "context": "コンテキストウィンドウ", "required": "入力が必要", "streaming": "ストリーミング", "supported": "対応", "unsupported": "非対応", "toolCalling": "Codex ツールプロトコル", "typedToolCalls": "構造化ツール呼び出しを検証済み", "toolCallingUnavailable": "構造化ツール呼び出しは未検証", "chatOnly": "チャットのみ", "reasoning": "推論", "detected": "検出済み", "notDetected": "未検出", "serverResume": "上流で会話を保持", "remembers": "保持する", "localHistory": "保持しない（Vellum が履歴を保存）", "detectedModels": "検出されたモデル", "selectionHint": "選択して検証に通ったモデルだけを Codex カタログに追加します。", "verifyToImport": "選択してツール呼び出しを検証", "verificationRequired": "能力検証が必要", "timeout": "検出がタイムアウトしました", "unknown": "不明", "verifyModel": "検証", "verifyingModel": "検証中…",  "quotaWithRetry": "クォータ制限（HTTP 429 · {{seconds}}秒後に再試行）", "unauthorized": "認証失敗（HTTP 401/403）", "protocolError": "プロトコル形式エラー", "toolCallMissing": "構造化ツール呼び出しなし", "unsupportedOpenCodeProtocol": "Anthropic／Google ネイティブプロトコルは未対応です", "defaultModel": "既定モデル", "defaultModelHint": "すべてのモデルを Codex カタログに追加し、ここでは Provider 作成後の初期モデルだけを選びます。", "select": "選択", "wireHint": "Provider が受け付ける API プロトコルです。レスポンス JSON の形式ではありません。", "manualPlaceholder": "未検出。手動で入力", "settingsTitle": "エンドポイント検出設定", "requestSize": "リクエストサイズ", "preferredWire": "優先 API 形式", "preferredWireValue": "Responses を試し、次に Chat Completions", "contextSource": "コンテキスト長のソース", "contextSourceValue": "手動設定、エンドポイント情報、モデルキャッシュ、Codex カタログの順に使用", "history": "会話履歴の保存", "historyValue": "上流がセッション継続に対応しない場合、Vellum が暗号化して保存します。" },
      "modelCatalog": { "rename": "名前を変更", "renameProvider": "Provider の表示名", "renameModel": "モデルの表示名", "renameHint": "表示名だけを変更します。送信されるのは引き続き上流の id で、Codex の既存ルートにも影響しません。", "allowPrivateNetworkHttp": "プライベートネットワークへの平文 HTTP を許可", "allowPrivateNetworkHttpHint": "LAN や Tailscale などのアドレス向け。既定ではループバック以外への平文 HTTP は拒否されます。これを有効にするとプライベートネットワーク（LAN、CGNAT、Tailscale）アドレスへの接続が許可されます。公開インターネットへの平文 HTTP は引き続き拒否されます。", "renameModelPlaceholder": "空欄なら上流の id を表示", "renameSave": "保存", "renameCancel": "キャンセル", "deprecated": "提供終了", "vision": "画像", "visionOn": "このモデルは画像入力に対応します", "visionOff": "テキストのみ。チェックすると Codex が添付を許可します", "visionHint": "画像対応は自動検出できません。テキスト専用のエンドポイントでも画像付きリクエストに 200 を返し、モデルが答えを作ってしまいます。モデルの実際の対応に合わせて設定してください。", "tokenUnit": "token", "effort": "Effort", "responses": "Responses", "chat": "Chat Completions", "title": "モデルカタログ", "hint": "選択したモデルが Codex モデルカタログに表示されます。", "empty": "Provider はまだありません。上のフォームから追加してください。", "countSelected": "{{selected}} / {{total}} 個", "count": "{{count}} 個", "unknownWindow": "ウィンドウ不明", "reasoning": "推論", "noReasoning": "推論なし", "auto": "自動", "capabilityMissing": "この Provider のモデル能力はまだ取得されていません。", "recent": "最近使用", "reprobe": "能力を再検出", "reprobeInProgress": "選択中の {{count}} モデルを検証しています…", "reprobeSummary": "選択中のモデル {{succeeded}}/{{targeted}} を検証しました", "reprobeSummaryWithFailures": "選択中のモデル {{succeeded}}/{{targeted}} を検証、{{failed}} 件失敗", "effortNotProbed": "未検出", "effortUnverified": "検証できません", "effortReasonIgnored": "Provider が意図的に無効な Effort 値も成功として受け入れたため、low／medium／high などが実際に反映されるか証明できません。同じ検証を繰り返しても結果は通常変わりません。", "effortReasonQuota": "Effort の検証は、Provider のクォータまたはアカウント権限によって妨げられました{{detail}}", "effortReasonProvider": "Effort の検証中に Provider エラー、タイムアウト、または不完全な応答が発生しました{{detail}}", "effortReasonUnknown": "対応レベルを検証するのに十分な証拠を取得できませんでした{{detail}}", "retryEffortProbe": "Effort の検証を再試行", "footerNote": "Provider の有効化・無効化はすぐ保存されますが、Proxy の再起動後に有効になります。モデルカタログは Codex の再起動後に再読み込みされます。完了までは「反映待ち」と表示します。", "windowEdit": "最大コンテキスト長を設定", "windowHint": "このモデルの最大コンテキスト長を設定します", "windowAuto": "自動", "windowManual": "手動で設定した値です。空欄にすると検出値に戻ります。", "windowUnavailable": "このモデルはまだ Codex カタログに入っていないため、設定先がありません。", "windowInvalid": "最大コンテキスト長は 0 より大きい数値か、自動にする場合は空欄にしてください。", "windowSaveFailed": "最大コンテキスト長を保存できませんでした：{{detail}}" }
    }
  },
  "log": {
    "title": "ログ",
    "activityTitle": "Token アクティビティ",
    "loading": "ログを読み込み中…",
    "heading": "Token 使用量とリクエストログ",
    "days_one": "{{count}} 日",
    "days_other": "{{count}} 日",
    "boot_one": "起動 {{count}} 回 · PID {{pid}} · 前回起動 {{time}}",
    "boot_other": "起動 {{count}} 回 · PID {{pid}} · 前回起動 {{time}}",
    "bootFirst": "初回起動 · PID {{pid}}",
    "stats": {
      "total": "累計 Token 数",
      "peak": "Token ピーク",
      "longestRequest": "最長リクエスト時間",
      "currentStreak": "現在の連続記録",
      "longestStreak": "最長連続記録"
    },
    "providers": {
      "title": "Provider 別の累計 Token",
      "note": "OpenAI は Codex プロファイルに合わせ、第三者は upstream の input + output を集計します",
      "others": "その他の Provider", "fromProfile": "Codex プロファイル由来", "segmentAria": "{{provider}}：累計トークンの {{percent}}、{{value}}", "accountCount_one": "（{{count}} アカウント）",
      "accountCount_other": "（{{count}} アカウント）"
    },
    "tokens": "{{value}} Token",
    "requests": {
      "title": "リクエスト詳細",
      "note": "最新 {{count}} 件のみ表示",
      "empty": "リクエストログはありません。Codex が最初のリクエストを送ると表示されます。",
      "filterEmpty": "現在のフィルター条件に一致するリクエストはありません。",
      "filter": { "statusAll": "すべて", "statusFailed": "失敗のみ", "providerAll": "すべての Provider" },
      "cached": "キャッシュ {{percent}}%",
      "connection": "conn {{id}}",
      "streamQualityTitle": "ストリーム品質：{{quality}}",
      "streamQuality": {
        "incremental": "増分",
        "end_flush": "終了時の一括出力",
        "buffered": "バッファ",
        "no_delta": "差分なし"
      },
      "subagentChildren_one": "サブエージェント {{count}} 件",
      "subagentChildren_other": "サブエージェント {{count}} 件",
      "subagentChildrenTitle_one": "派生したサブエージェント {{count}} 件を表示",
      "subagentChildrenTitle_other": "派生したサブエージェント {{count}} 件を表示"
    },
    "systemEvents": { "title": "システムイベント" },
    "compaction": {
      "title": "圧縮",
      "note": "自動圧縮の判定。リクエスト行とは分けて表示します",
      "empty": "圧縮イベントはまだありません。",
      "tokens": "{{before}} → {{after}}",
      "items": "アイテム {{before}} → {{after}}",
      "threshold": "しきい値 {{percent}}%",
      "window": "{{active}} / {{window}} コンテキスト",
      "checkpoint": "checkpoint {{id}}（第 {{generation}} 世代）",
      "noCheckpoint": "永続 checkpoint なし（stateless）"
    },
    "subagent": {
      "title": "サブエージェント",
      "note": "1 行が 1 つのサブエージェント実行 —— 展開すると requested → child → completed のタイムラインが見えます",
      "empty": "サブエージェントの実行はまだありません。",
      "summary": { "label": "サブエージェント実行の概要", "total": "合計 {{count}} 件", "completed": "完了 {{count}}", "active": "実行中 {{count}}", "attention": "要確認 {{count}}" },
      "call": "call {{id}}",
      "child": "child {{id}}",
      "parent": "親 {{id}}",
      "locateParent": "親リクエストを表示（{{id}}）",
      "locateChild": "子リクエストを表示（{{id}}）",
      "requestedAt": "要求 {{time}}",
      "completedAt": "終了 {{time}}",
      "linkLabel": "関連：{{value}}",
      "outcome": "結果：{{value}}",
      "error": "エラー：{{value}}",
      "unknownModel": "不明なモデル",
      "state": {
        "requested": "リクエスト済み",
        "running": "実行中",
        "completed": "完了",
        "failed": "失敗",
        "cancelled": "キャンセル",
        "ambiguous": "判定不能",
        "unlinked": "未紐付け"
      },
      "link": {
        "exact": "厳密な紐付け",
        "heuristic": "推定の紐付け",
        "unlinked": "紐付けなし"
      },
      "timeline": {
        "requested": "リクエスト",
        "child": "子リクエスト",
        "completed": "完了",
        "pending": "待機中",
        "noChildLink": "子リクエストが特定できません"
      }
    },
    "invokes": {
      "title": "デスクトップ呼び出し",
      "note": "直近 {{count}} 件の Tauri invoke — 成功と失敗",
      "empty": "このセッションで記録されたデスクトップ呼び出しはありません。",
      "ok": "ok",
      "error": "error"
    },
    "errors": {
      "partialRefresh": "一部のデータを更新できませんでした：{{detail}}"
    }
  },
  "onboarding": {
    "acts": { "what": "概要", "connect": "接続", "features": "機能", "launch": "起動" },
    "folio": { "1": "一", "2": "二", "3": "三", "4": "四" },
    "ui": { "providerSeparator": "、", "back": "戻る", "skipHint": "Provider を接続せずに進み、後でモデルページから追加できます。", "skip": "今はスキップ", "continue": "続ける", "enter": "Vellum に入る", "enterWithoutProxy": "Proxy を起動せずに入る", "start": "開始", "skipSetup": "設定済みなので直接入る", "unwritten": "第 {{step}} 幕、未開始", "visited": "既読（戻れます）", "login": "サインイン", "collapse": "折りたたむ", "fillEndpoint": "エンドポイントを入力", "connected": "接続済み", "unavailable": "利用不可", "waitingAuth": "認証を待機中", "notConnected": "未接続", "waitingAuthEllipsis": "認証を待機中…", "addAnother": "別の接続を追加", "enterCode": "ブラウザーでこのコードを入力", "providerType": "Provider の種類", "customEndpoint": "カスタム API エンドポイント", "opencodeHint": "OpenCode Zen は公式の固定エンドポイントを使用します。API key だけを入力すると、Vellum が対応モデルを取得して検証します。", "opencodeApiKey": "OpenCode Zen API key", "opencodeApiKeyPlaceholder": "OpenCode Zen API key を貼り付け", "displayName": "表示名", "displayNamePlaceholder": "例：セルフホスト vLLM", "endpoint": "エンドポイント", "optionalPlaceholder": "不要なら空欄", "endpointHint": "空欄にすると、このエンドポイントは検証されません。", "probing": "検出中…", "probeAndAdd": "検出して追加", "notConnectedYet": "まだ接続されていません" },
    "overture": { "lead": "削り、書き直す。", "history": "中世のヴェラムは貴重で、一度きりでは使えませんでした。ページがいっぱいになると、古い文字を削り落として書き直し、その痕跡はうっすらと残りました。", "mission": "Vellum もコンテキストに同じことをします。ウィンドウがいっぱいになると切り詰めるのではなく書き直し、大事な内容はそのまま残ります。", "subtitle": "このコンピューターだけで動く Codex Proxy — 次の四幕はこのページに記されています" },
    "what": { "axisTargets": "ChatGPT ／ Grok ／ カスタム", "title": "中央でつなぐもの", "lead": "Codex は元のエンドポイントを呼び続けます。Vellum は中央で、選択した Provider にリクエストを転送します。Codex の設定を編集せずに Provider、モデル、コンテキストを切り替えられます。", "axisAria": "Codex CLI からローカル Vellum Proxy を経由して ChatGPT、Grok、またはカスタムエンドポイントへ", "client": "あなたのクライアント", "local": "ローカル — 転送されません", "answering": "回答する側", "noConfigTitle": "設定ファイルを編集しない", "noConfigBody": "起動時に Vellum が Codex のエンドポイントを引き受け、停止時に元の設定へ戻します。手動編集や中途半端な設定は不要です。", "noTruncateTitle": "強制的な切り捨てなし", "noTruncateBody": "しきい値に近づくと、目標、完了した作業、次の手順をチェックポイントにして、履歴を切らずに続行します。", "privacy": "すべてこのコンピューター内で処理されます。Vellum にサーバーはなく、会話が私たちを経由することもありません。認証情報はローカルで暗号化されます。" },
    "connect": { "title": "Provider を接続", "lead": "はじめに必要な Provider は 1 つだけです。後から追加することも、複数を同時に有効にしておくこともできます。セッションごとに別の Provider を使え、上限に近い Provider が先に表示されます。", "chatgptClaim": "既存のサブスクリプションを使用", "chatgptDetail": "公式のデバイスコードフローでサインインします。API key は不要です。サブスクリプションの Reset クレジットはモデルページで利用できます。", "grokClaim": "公式 CLI のログインを使用", "grokDetail": "このコンピューターに Grok CLI が必要です。ログイン後は複数のアカウントを連携でき、残量は個別に集計されます。", "grokUnavailable": "Grok CLI が未導入か、現在検出できません。", "customName": "カスタムエンドポイント", "customClaim": "OpenAI 互換サービス", "customDetail": "エンドポイントと API key を入力すると、Vellum が利用可能なモデルとコンテキスト長を検出します。自前運用、Proxy、第三者サービスもこの経路を使います。", "codexToolProtocolUnavailable": "エンドポイントには接続できますが、Codex が実行できる構造化ツール呼び出しを返すモデルがありません。vLLM、Ollama、または llama.cpp でツール呼び出しを有効にしてください。", "credentialNote": "認証情報はシステムのキーチェーンで暗号化してローカルに保存します。Codex 設定やログには書き込みません。" },
    "features": { "title": "すでに利用できる機能", "lead": "追加設定なしで利用できます。この幕では機能の場所と、後で変更する場所を案内します。", "resetTerm": "Reset クレジット\nここで使用", "modelsPage": "モデル", "resetBody": "ChatGPT アカウントの Reset クレジットはアカウントごとに表示され、使用後すぐに更新されます。", "sessionTerm": "各ウィンドウ\n個別に計算", "todayPage": "現況", "sessionBody": "各 Codex ウィンドウは独自の会話とコンテキストを持ちます。現況ページでは平均値ではなく、圧縮しきい値に最も近いセッションを優先表示します。" },
    "launch": { "title": "Codex を接続", "runningTitle": "Vellum を使用中", "lead": "起動すると Vellum が Codex のエンドポイント設定を引き受け、停止時に元の状態へ戻します。いつでも元に戻せます。", "runningLead": "エンドポイントは管理され、リクエストは接続済みの Provider に転送されます。停止すると Vellum 導入前の設定に戻ります。", "startProxy": "Proxy を起動", "noProviderHint": "まだ Provider が接続されていません。起動はできますが、接続するまでモデルは回答できません。", "connectedProviders": "接続済み Provider", "howToStart": "開始方法", "howToStartValue": "新しい Codex ウィンドウを開きます。既存のウィンドウは、Vellum を使うには再起動が必要です。", "howToStop": "停止方法", "howToStopValue": "現況ページで「Proxy を停止して Codex を復元」を選びます。", }
  }
};

export default ja;
