/**
 * Always-on status bar.
 */
import { useTranslation } from "react-i18next";
import { noticeText } from "@/lib/notice";
import { headline, type SystemStatus } from "@/lib/status";
import { Btn, Pill } from "@/components/ui";
import { UpdateIndicator } from "@/components/UpdateIndicator";
import { vellumUpdateState } from "@/lib/vellumUpdate";

export function StatusBar({
  status,
  refreshing,
  refreshError,
  onRefresh,
  onOpenUpdates,
}: {
  status: SystemStatus;
  refreshing: boolean;
  refreshError: string | null;
  onRefresh: () => void;
  onOpenUpdates?: () => void;
}) {
  const { t } = useTranslation();
  const h = headline(status);
  /* 執行狀態有列出原因就照列；只有連線自己要求重啟時，後端沒有給原因，
     這裡補一句白話。 */
  const restartTitle = h.restartReasons.length
    ? h.restartReasons.map((reason) => noticeText(reason, t)).join("\n")
    : h.bridgeRestart
      ? t("status.restartReasonBridge")
      : undefined;

  return (
    <header className="statusbar">
      <span className={`statusbar__state statusbar__state--${h.tone}`}>
        <i className="pill__dot" />
        {t(h.labelKey)}
      </span>

      {h.model ? (
        <span className="statusbar__model">
          <span className="statusbar__muted">
            {h.routeSource === "telemetry"
              ? t("status.lastSuccessfulRequest")
              : t("status.defaultRoute")}
          </span>
          <b className={h.modelIsLive ? undefined : "statusbar__model--stale"}>{h.model}</b>
          {h.provider ? <span className="statusbar__sep">{h.provider}</span> : null}
        </span>
      ) : (
        <span className="statusbar__muted">{t("status.noProviderYet")}</span>
      )}

      {h.endpoint ? (
        <span className="statusbar__muted statusbar__endpoint">
          {h.endpoint.replace(/^https?:\/\//, "")}
        </span>
      ) : null}

      <span className="statusbar__spacer" />

      {h.quotaRemaining !== null ? (
        <span className="statusbar__muted">
          {t("status.quotaRemaining", { percent: h.quotaRemaining })}
        </span>
      ) : null}

      {/* 待重啟是尚未套用的變更，不是故障。只在右側用琥珀色提醒一次；左側
          繼續陳述 Proxy 的真實狀態，避免同一句警告出現兩次。 */}
      {h.restartRequired ? (
        <Pill tone="warn" dot title={restartTitle}>
          {t("status.restartCodexRequired")}
        </Pill>
      ) : null}
      <UpdateIndicator state={status.updates ? vellumUpdateState(status.updates, { checking: false }) : { kind: "current", checkedAt: null }} onClick={onOpenUpdates ?? (() => {})} />

      {/* 一般通報也維持警告色；只有真正的 provider/proxy 故障才使用紅色，
          讓錯誤與「需要稍後處理」保有清楚的嚴重度差異。 */}
      {h.notice ? <Pill tone="warn" dot>{noticeText(h.notice, t)}</Pill> : null}

      {h.error ? <Pill tone="crit" dot>{h.error}</Pill> : null}
      {!h.error && refreshError ? <Pill tone="warn" dot>{refreshError}</Pill> : null}

      <Btn soft onClick={onRefresh} disabled={refreshing}>
        {refreshing ? t("common.refreshing") : t("common.refresh")}
      </Btn>
    </header>
  );
}
