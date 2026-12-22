/**
 * 網頁搜尋。開關立即生效 —— 工具是逐次請求從 Codex 的 tools 裡拿掉／留下的，
 * 引擎在設定變了之後自己重建，所以這裡不需要任何「重啟才生效」的提示。
 */
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocaleFormat } from "@/i18n/useLocaleFormat";
import { api } from "@/lib/api";
import { noticeText } from "@/lib/notice";
import { operationalErrorKey } from "@/lib/operationalError";
import {
  SEARCH_REACHES,
  domainRuleCount,
  formatDomainList,
  isOn as webSearchIsOn,
  needsBraveKey,
  parseDomainList,
  reachOf,
  setReach,
  turnOff,
  turnOn,
} from "@/lib/webSearch";
import { Btn, Cap, Card, Notice, Row, Rows, Segment, State, Toggle, Tray } from "@/components/ui";
import type { WebSearchProbeResult, WebSearchSettings, WebSearchSettingsView } from "@/types";

export function WebSearch({
  loaded,
  onError,
}: {
  /** 從後端讀到的設定。重新整理會換一份新的，編輯中的草稿跟著重設。 */
  loaded: WebSearchSettingsView;
  onError: (message: string | null) => void;
}) {
  const { t } = useTranslation();
  const { sinceLabel } = useLocaleFormat();
  const [webSearch, setWebSearch] = useState(loaded);
  const [braveKeyDraft, setBraveKeyDraft] = useState("");
  const [allowDraft, setAllowDraft] = useState(() => formatDomainList(loaded.settings.domainPolicy.allow));
  const [blockDraft, setBlockDraft] = useState(() => formatDomainList(loaded.settings.domainPolicy.block));
  const [webSearchSaving, setWebSearchSaving] = useState(false);
  const [webSearchNotice, setWebSearchNotice] = useState<string | null>(null);
  const [searchProbe, setSearchProbe] = useState<WebSearchProbeResult | null>(null);
  const [searchProbeError, setSearchProbeError] = useState<string | null>(null);
  /** 我們什麼時候問的。上游那筆結果是何時算的，我們不知道，就不假裝知道。 */
  const [searchProbedAt, setSearchProbedAt] = useState<number | null>(null);
  const [searchProbing, setSearchProbing] = useState(false);
  const saveGeneration = useRef(0);

  useEffect(() => {
    setWebSearch(loaded);
    setAllowDraft(formatDomainList(loaded.settings.domainPolicy.allow));
    setBlockDraft(formatDomainList(loaded.settings.domainPolicy.block));
  }, [loaded]);

  /**
   * 樂觀更新 + generation 守衛：連按兩下時，後到的回應不能覆蓋先按的那次。
   * 金鑰走 options，不混進 settings —— 後端也不會把它序列化進設定檔。
   */
  async function saveWebSearch(
    next: WebSearchSettings,
    options: { braveApiKey?: string; clearBraveApiKey?: boolean } = {},
  ) {
    const previous = webSearch;
    const generation = ++saveGeneration.current;
    setWebSearch({ ...webSearch, settings: next });
    setWebSearchSaving(true);
    setWebSearchNotice(null);
    onError(null);
    try {
      const saved = await api.setWebSearchSettings(next, options);
      if (generation !== saveGeneration.current) return;
      setWebSearch(saved);
      setAllowDraft(formatDomainList(saved.settings.domainPolicy.allow));
      setBlockDraft(formatDomainList(saved.settings.domainPolicy.block));
      setBraveKeyDraft("");
      setWebSearchNotice(t("settings.page.saved"));
    } catch (cause) {
      if (generation !== saveGeneration.current) return;
      setWebSearch(previous);
      onError(t("settings.page.errors.webSearchSave", { detail: String(cause) }));
    } finally {
      if (generation === saveGeneration.current) setWebSearchSaving(false);
    }
  }

  /**
   * 連線測試。
   *
   * 一定要有「測過了」的回饋：結果數字可能剛好跟上次一樣，沒有時間戳的話
   * 使用者不知道到底測了沒。失敗也記時間 —— 記的是我們什麼時候問的。
   */
  async function runSearchProbe() {
    setSearchProbing(true);
    setSearchProbeError(null);
    try {
      const result = await api.probeWebSearch();
      setSearchProbe(result);
    } catch (cause) {
      setSearchProbe(null);
      setSearchProbeError(String(cause));
    } finally {
      setSearchProbedAt(Math.floor(Date.now() / 1000));
      setSearchProbing(false);
    }
  }

  /* 「兩個關」在 lib/webSearch.ts 收斂，畫面只讀結論 —— 那件事有測試把 Rust
     端的規則鎖住。Brave 是唯一的後端，開著沒金鑰就是還沒設定完。 */
  const searchSettings = webSearch.settings;
  const hasBraveKey = webSearch.hasBraveApiKey;
  const searchOn = webSearchIsOn(searchSettings);
  const searchNeedsBraveKey = needsBraveKey(searchSettings, hasBraveKey);
  const searchReach = reachOf(searchSettings);
  const domainsDirty =
    parseDomainList(allowDraft).join("\n") !== searchSettings.domainPolicy.allow.join("\n") ||
    parseDomainList(blockDraft).join("\n") !== searchSettings.domainPolicy.block.join("\n");

  return (
    <Card>
      <div className="rowline">
        <Cap>{t("settings.page.webSearch.title")}</Cap>
        <Toggle
          label={t("settings.page.webSearch.toggle")}
          checked={searchOn}
          onChange={(value) =>
            void saveWebSearch(value ? turnOn(searchSettings) : turnOff(searchSettings))
          }
        />
      </div>
      <p className="prose" style={{ marginTop: 10 }}>
        {t("settings.page.webSearch.description")}
      </p>

      {webSearch.migrationNotice ? (
        <p className="note" style={{ marginTop: 8 }}>
          <State tone="warn" label={t("common.notice.warn")} />{" "}
          {noticeText(webSearch.migrationNotice, t)}
        </p>
      ) : null}

      {searchOn ? (
        <>
          <Rows>
            {/* Brave 是唯一的後端；開著沒有金鑰就是還沒設定完，查詢一律失敗。
                狀態燈跟輸入框放在同一列，不裝飾成另一個不相干的事實。 */}
            <Row label={t("settings.page.webSearch.braveKey")}>
              <span className="keyfield">
                <input
                  className="input"
                  type="password"
                  autoComplete="off"
                  value={braveKeyDraft}
                  placeholder={
                    hasBraveKey
                      ? t("settings.page.webSearch.braveKeySaved")
                      : t("settings.page.webSearch.braveKeyPlaceholder")
                  }
                  onChange={(event) => setBraveKeyDraft(event.target.value)}
                />
                <Btn
                  mini
                  soft
                  disabled={!braveKeyDraft.trim() || webSearchSaving}
                  onClick={() =>
                    void saveWebSearch(searchSettings, {
                      braveApiKey: braveKeyDraft.trim(),
                    })
                  }
                >
                  {t("common.save")}
                </Btn>
                {hasBraveKey ? (
                  <Btn
                    mini
                    soft
                    disabled={webSearchSaving}
                    onClick={() =>
                      void saveWebSearch(searchSettings, { clearBraveApiKey: true })
                    }
                  >
                    {t("common.remove")}
                  </Btn>
                ) : null}
                {searchNeedsBraveKey ? (
                  <State tone="warn" label={t("status.pending")} />
                ) : (
                  <State tone="ok" label={t("status.live")} />
                )}
              </span>
              <span className="rows__hint" style={{ display: "block" }}>
                {searchNeedsBraveKey
                  ? t("settings.page.webSearch.needsBraveKey")
                  : t("settings.page.webSearch.braveKeyHint")}
              </span>
            </Row>

            <Row label={t("settings.page.webSearch.reach")}>
              <Segment
                options={SEARCH_REACHES.map((reach) => ({
                  value: reach.value,
                  label: t(reach.labelKey),
                }))}
                value={searchReach}
                onChange={(next) => void saveWebSearch(setReach(searchSettings, next))}
              />
              <span className="rows__hint" style={{ display: "block" }}>
                {t(`settings.page.webSearch.reachHint.${searchReach}`)}
              </span>
            </Row>

            <Row label={t("settings.page.webSearch.probe")}>
              <span className="runtime-control">
                <span className="runtime-control__copy rows__hint">
                  {searchProbing
                    ? t("settings.page.webSearch.probing")
                    : searchProbeError
                      ? <Notice tone="warn" raw={searchProbeError}>{t(operationalErrorKey(searchProbeError))}</Notice>
                      : searchProbe
                        ? t(
                            searchProbe.resultCount > 0
                              ? "settings.page.webSearch.probeOk"
                              : "settings.page.webSearch.probeEmpty",
                            { count: searchProbe.resultCount },
                          )
                        : t("settings.page.webSearch.probeHint")}
                  {searchProbedAt && !searchProbing ? (
                    <span className="literal" style={{ marginInlineStart: 8 }}>
                      {t("settings.page.webSearch.probedAt", {
                        when: sinceLabel(searchProbedAt, t("common.justNow")),
                      })}
                    </span>
                  ) : null}
                </span>
                <Btn soft disabled={searchProbing || webSearchSaving} onClick={() => void runSearchProbe()}>
                  {searchProbing
                    ? t("common.processing")
                    : t("settings.page.webSearch.probeAction")}
                </Btn>
              </span>
            </Row>
          </Rows>

          {/* 網域限制是裝一次的東西，數量不固定 —— 收進托盤，收起來時顯示條數。 */}
          <div style={{ marginTop: 16 }}>
            <p className="note">
              {t("tabPolish.allowed", {
                domains: searchSettings.domainPolicy.allow.join(", ") || t("tabPolish.anyDomain"),
              })}
              <br />
              {t("tabPolish.blocked", {
                domains: searchSettings.domainPolicy.block.join(", ") || t("tabPolish.noBlocked"),
              })}
            </p>
            <Tray
              label={t("tabPolish.domainRules", { count: domainRuleCount(searchSettings) })}
            >
              <div className="field" style={{ marginTop: 12 }}>
                <label className="field__label" htmlFor="websearch-allow">
                  {t("settings.page.webSearch.domainAllow")}
                </label>
                <textarea
                  id="websearch-allow"
                  className="input"
                  rows={3}
                  value={allowDraft}
                  onChange={(event) => setAllowDraft(event.target.value)}
                />
              </div>
              <div className="field" style={{ marginTop: 12 }}>
                <label className="field__label" htmlFor="websearch-block">
                  {t("settings.page.webSearch.domainBlock")}
                </label>
                <textarea
                  id="websearch-block"
                  className="input"
                  rows={3}
                  value={blockDraft}
                  onChange={(event) => setBlockDraft(event.target.value)}
                />
              </div>
              <p className="field__hint" style={{ marginTop: 10 }}>
                {t("settings.page.webSearch.domainHint")}
              </p>
              <div className="rowline" style={{ marginTop: 12 }}>
                <Btn
                  soft
                  disabled={!domainsDirty || webSearchSaving}
                  onClick={() =>
                    void saveWebSearch({
                      ...searchSettings,
                      domainPolicy: {
                        allow: parseDomainList(allowDraft),
                        block: parseDomainList(blockDraft),
                      },
                    })
                  }
                >
                  {t("common.save")}
                </Btn>
              </div>
            </Tray>
          </div>
        </>
      ) : null}

      {webSearchSaving || webSearchNotice ? (
        <p className="note" role="status" style={{ marginTop: 12 }}>
          {webSearchSaving ? t("common.processing") : webSearchNotice}
        </p>
      ) : null}
    </Card>
  );
}
