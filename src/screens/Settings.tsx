/**
 * 設定 —— 調一次就不再碰的東西。這一頁只負責讀資料與分組，三組內容各自
 * 在 `settings/` 底下。
 */
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/lib/api";
import { operationalErrorKey } from "@/lib/operationalError";
import { Notice } from "@/components/ui";
import { Maintenance } from "@/screens/settings/Maintenance";
import { Preferences } from "@/screens/settings/Preferences";
import { WebSearch } from "@/screens/settings/WebSearch";
import type { CatalogVersion, Route, RuntimeStatus, WebSearchSettingsView } from "@/types";

const GROUPS = ["general", "network", "diagnostics"] as const;

export function Settings({
  onChanged,
  refreshVersion,
  onRefreshComplete,
}: {
  onChanged: () => void;
  refreshVersion: number;
  onRefreshComplete: (version: number) => void;
}) {
  const { t } = useTranslation();
  const [settingsGroup, setSettingsGroup] = useState<string>("general");
  const index = useRef<HTMLElement>(null);
  const [stuck, setStuck] = useState(false);
  const [routes, setRoutes] = useState<Route[]>([]);
  const [runtime, setRuntime] = useState<RuntimeStatus | null>(null);
  const [versions, setVersions] = useState<CatalogVersion[]>([]);
  const [webSearch, setWebSearch] = useState<WebSearchSettingsView | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver((entries) => {
      const visible = entries.filter((entry) => entry.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top);
      const group = (visible[0]?.target as HTMLElement | undefined)?.dataset.settingsGroup;
      if (group) setSettingsGroup(group);
    }, { rootMargin: "-15% 0px -65% 0px" });
    document.querySelectorAll("[data-settings-group]").forEach((section) => observer.observe(section));
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const canvas = index.current?.closest(".canvas");
    if (!canvas) return;
    const onScroll = () => setStuck(canvas.scrollTop > 4);
    onScroll();
    canvas.addEventListener("scroll", onScroll, { passive: true });
    return () => canvas.removeEventListener("scroll", onScroll);
  }, []);

  useEffect(() => {
    let alive = true;
    const load = async () => {
      const apply = <T,>(promise: Promise<T>, onValue: (value: T) => void) =>
        promise.then((value) => {
          if (alive) onValue(value);
        });
      const results = await Promise.allSettled([
        apply(api.listRoutes(), setRoutes),
        apply(api.getRuntimeStatus(), setRuntime),
        apply(api.listCatalogVersions(), setVersions),
        apply(api.getWebSearchSettings(), setWebSearch),
      ]);
      if (!alive) return;
      const failures = results.filter(
        (result): result is PromiseRejectedResult => result.status === "rejected",
      );
      setError(
        failures.length
          ? t("settings.page.errors.partialRefresh", {
              detail: failures.map((failure) => String(failure.reason)).join(t("common.listSeparator")),
            })
          : null,
      );
      if (refreshVersion > 0) onRefreshComplete(refreshVersion);
    };
    void load();
    return () => {
      alive = false;
    };
  }, [refreshVersion]);

  return (
    <>
      {/* 索引本身當標題：各分組以標題字級排成一行，所在的那一組是墨，
          其餘是刮過的舊字，捲動時跟著換。 */}
      <h2 className="sr-only">{t("tabPolish.settingsTitle")}</h2>
      <nav ref={index} className="settings-index" data-stuck={stuck || undefined} aria-label={t("tabPolish.settingsIndex")}>
        {GROUPS.map((group) => (
          <a
            key={group}
            href={`#settings-${group}`}
            aria-current={settingsGroup === group ? "location" : undefined}
            onClick={() => setSettingsGroup(group)}
          >
            {t(`tabPolish.groups.${group}`)}
          </a>
        ))}
      </nav>

      {error ? <Notice tone="warn" raw={error}>{t(operationalErrorKey(error))}</Notice> : null}

      <section id="settings-general" className="settings-group" data-settings-group="general">
        {/* 頁首索引此刻正亮著這一組，緊接著再寫一次就是重複。 */}
        <h3 className="sr-only">{t("tabPolish.groups.general")}</h3>
        <Preferences routes={routes} />
      </section>
      <section id="settings-network" className="settings-group" data-settings-group="network">
        <h3>{t("tabPolish.groups.network")}</h3>
        {webSearch ? <WebSearch loaded={webSearch} onError={setError} /> : null}
      </section>
      <section id="settings-diagnostics" className="settings-group" data-settings-group="diagnostics">
        <h3>{t("tabPolish.groups.diagnostics")}</h3>
        <Maintenance
          runtime={runtime}
          versions={versions}
          onRuntime={setRuntime}
          onVersions={setVersions}
          onChanged={onChanged}
          onError={setError}
        />
      </section>
    </>
  );
}
