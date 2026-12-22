/**
 * 診斷與復原。平常用不到，出事時每一樣都要在：重新啟動 Codex、暫停接收
 * 請求、退回舊的模型選單、還原 Codex 設定、匯出紀錄、結束 Vellum。
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/lib/api";
import { noticeText } from "@/lib/notice";
import { Btn, Cap, Card, Empty, Row, Rows } from "@/components/ui";
import type { CatalogVersion, RestartResult, RestoreResult, RuntimeStatus } from "@/types";

export function Maintenance({
  runtime,
  versions,
  onRuntime,
  onVersions,
  onChanged,
  onError,
}: {
  runtime: RuntimeStatus | null;
  versions: CatalogVersion[];
  onRuntime: (next: RuntimeStatus) => void;
  onVersions: (next: CatalogVersion[]) => void;
  onChanged: () => void;
  onError: (message: string | null) => void;
}) {
  const { t } = useTranslation();
  const [codexRestarting, setCodexRestarting] = useState(false);
  const [restart, setRestart] = useState<RestartResult | null>(null);
  const [restartError, setRestartError] = useState<string | null>(null);
  const [restoreResult, setRestoreResult] = useState<RestoreResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [logExporting, setLogExporting] = useState(false);
  const [logExportPath, setLogExportPath] = useState<string | null>(null);

  async function repairCodex() {
    setBusy(true);
    onError(null);
    try {
      const result = await api.repairCodexConfig();
      setRestoreResult(result);
      onChanged();
    } catch (cause) {
      onError(t("settings.page.errors.restore", { detail: String(cause) }));
    } finally {
      setBusy(false);
    }
  }

  async function toggleDrain() {
    onError(null);
    try {
      onRuntime(
        await (runtime?.draining ? api.cancelGracefulDrain() : api.beginGracefulDrain()),
      );
      onChanged();
    } catch (cause) {
      onError(t("settings.page.errors.drain", { detail: String(cause) }));
    }
  }

  // 進行中的對話，或無法確認閒置而未能關閉時，讓使用者看過警告後明確覆寫。
  const restartCanForce = restart?.notice.code === "restartBlockedByCodexTurn"
    || ((restart?.notice.code === "restartProcessStillRunning"
      || restart?.notice.code === "restartProcessCloseTimedOut") && restart.notice.params.canForce === "true");

  // 關掉並重開 Codex Desktop，最多等 90 秒。中間畫面必須看得出來它在做事，
  // 否則使用者只會再按一次。
  async function restartCodex(force = false) {
    setCodexRestarting(true);
    setRestart(null);
    setRestartError(null);
    try {
      setRestart(await api.restartCodexSafely(force));
      onRuntime(await api.getRuntimeStatus());
      onChanged();
    } catch (cause) {
      setRestartError(t("settings.page.errors.restart", { detail: String(cause) }));
    } finally {
      setCodexRestarting(false);
    }
  }

  async function rollbackCatalog(versionId: string) {
    onError(null);
    try {
      onRuntime(await api.rollbackCatalogVersion(versionId));
      onVersions(await api.listCatalogVersions());
      onChanged();
    } catch (cause) {
      onError(t("settings.page.errors.rollback", { detail: String(cause) }));
    }
  }

  async function exportVellumLogs() {
    setLogExporting(true);
    setLogExportPath(null);
    onError(null);
    try {
      setLogExportPath(await api.exportVellumLogs());
    } catch (cause) {
      onError(t("settings.page.errors.logExport", { detail: String(cause) }));
    } finally {
      setLogExporting(false);
    }
  }

  return (
    <>
      <Card>
        <Cap>{t("settings.page.advanced.title")}</Cap>
        <Rows>
          <Row label={t("settings.page.advanced.restartTitle")}>
            <span className="runtime-control">
              <span
                className={`runtime-control__copy rows__hint${restartError || (restart && !restart.restarted) ? " rows__hint--warn" : ""}`}
                role="status"
              >
                {codexRestarting
                  ? t("settings.page.advanced.restarting")
                  : restartError ?? (restart ? noticeText(restart.notice, t) : t("settings.page.advanced.restartHint"))}
              </span>
              <Btn
                soft
                disabled={codexRestarting}
                onClick={() => void restartCodex()}
              >
                {codexRestarting ? t("settings.page.advanced.restartingAction") : t("settings.page.advanced.restartAction")}
              </Btn>
              {restartCanForce ? (
                <Btn soft disabled={codexRestarting} onClick={() => void restartCodex(true)}>
                  {t("settings.page.advanced.restartAnyway")}
                </Btn>
              ) : null}
            </span>
          </Row>
          {runtime?.restartRequired
            ? runtime.restartReasons.map((reason) => (
                <Row key={reason.code} label={t("settings.page.advanced.restartRequired")}>
                  {noticeText(reason, t)}
                </Row>
              ))
            : null}
          {(runtime?.liveApplied ?? []).map((item) => (
            <Row key={item.code} label={t("settings.page.advanced.applied")}>
              {noticeText(item, t)}
            </Row>
          ))}
          <Row label={t("settings.page.advanced.activeRequests")}>{runtime?.activeRequests ?? "—"}</Row>
          <Row label={t("settings.page.advanced.drainTitle")}>
            <span className="runtime-control">
              <span className="runtime-control__copy">
                <span>
                  {runtime?.draining
                    ? t("settings.page.advanced.draining")
                    : t("settings.page.advanced.accepting")}
                </span>
                <span className="rows__hint">{t("settings.page.advanced.drainHint")}</span>
              </span>
              <Btn soft onClick={() => void toggleDrain()}>
                {runtime?.draining ? t("settings.page.advanced.resume") : t("settings.page.advanced.stop")}
              </Btn>
            </span>
          </Row>
        </Rows>
      </Card>

      <Card quiet>
        <Cap>{t("settings.page.advanced.catalogHistory")}</Cap>
        <Rows>
          <Row label={t("settings.page.advanced.catalogVersion")}>
            {runtime?.activeCatalogVersion ?? t("settings.page.advanced.notCreated")}
          </Row>
          {versions.map((version) => (
            <Row key={version.id} label={version.id}>
              <span className="rowline">
                <span className="rows__hint">
                  {new Date(version.createdAt * 1000).toLocaleString()}
                </span>
                <Btn soft onClick={() => void rollbackCatalog(version.id)}>
                  {t("settings.page.advanced.rollback")}
                </Btn>
              </span>
            </Row>
          ))}
        </Rows>
        {versions.length ? null : <Empty>{t("settings.page.advanced.noVersions")}</Empty>}
      </Card>

      <Card>
        <Cap>{t("settings.page.restore.title")}</Cap>
        <p className="prose" style={{ marginTop: 10 }}>
          {t("settings.page.restore.description")}
        </p>
        <div className="rowline" style={{ marginTop: 16 }}>
          <Btn soft onClick={() => void repairCodex()} disabled={busy}>
            {busy ? t("common.processing") : t("settings.page.restore.action")}
          </Btn>
        </div>
        {restoreResult ? (
          <>
            <Rows>
              {restoreResult.cleared.length ? (
                restoreResult.cleared.map((item) => (
                  <Row key={item} label={t("settings.page.restore.cleared")}>{item}</Row>
                ))
              ) : (
                <Row label={t("settings.page.restore.result")}>{t("settings.page.restore.nothingToClear")}</Row>
              )}
            </Rows>
            <p className="note" style={{ marginTop: 12 }}>
              {t("settings.page.restore.preserved", { items: restoreResult.preserved.join(t("common.itemSeparator")) })}
            </p>
          </>
        ) : null}
      </Card>

      <Card quiet>
        <Cap>{t("settings.page.logs.title")}</Cap>
        <p className="note" style={{ marginTop: 10 }}>
          {t("settings.page.logs.description")}
        </p>
        <div className="rowline" style={{ marginTop: 16 }}>
          <Btn soft disabled={logExporting} onClick={() => void exportVellumLogs()}>
            {logExporting ? t("settings.page.logs.exporting") : t("settings.page.logs.export")}
          </Btn>
          <span className="rows__hint">
            {logExportPath
              ? t("settings.page.logs.exported", { path: logExportPath })
              : t("settings.page.logs.hint")}
          </span>
        </div>
      </Card>

      <Card quiet>
        <Cap>{t("settings.page.app.title")}</Cap>
        <div className="rowline" style={{ marginTop: 6 }}>
          <Btn soft onClick={() => void api.exitVellum()}>{t("settings.page.app.exit")}</Btn>
          <span className="rows__hint">
            {t("settings.page.app.exitHint")}
          </span>
        </div>
      </Card>
    </>
  );
}
