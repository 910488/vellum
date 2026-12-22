/**
 * 一般與顯示：語言、外觀，以及現況頁要列出哪些 Provider。
 * 都只存在這台電腦的 localStorage，不經過後端。
 */
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { getLocalePreference, setLocalePreference } from "@/i18n";
import { I18N_LANGUAGE_SELECTOR_ENABLED, type LocalePreference } from "@/i18n/locale";
import { readThemePreference, setThemePreference, type ThemePreference } from "@/lib/theme";
import { Cap, Card, Row, Rows, Segment } from "@/components/ui";
import type { Route } from "@/types";

const DASHBOARD_KEY = "vellum.dashboard.providers";

/** 存過的選擇扣掉已刪除的線路；一個都不剩時就列出所有啟用中的。 */
function readShownProviders(routes: Route[]): string[] {
  let saved: string[] = [];
  try {
    saved = JSON.parse(window.localStorage.getItem(DASHBOARD_KEY) ?? "[]") as string[];
  } catch {
    saved = [];
  }
  const known = saved.filter((id) => routes.some((route) => route.id === id));
  return known.length ? known : routes.filter((route) => route.enabled).map((route) => route.id);
}

export function Preferences({ routes }: { routes: Route[] }) {
  const { t } = useTranslation();
  const [localePreference, setLocalePreferenceState] = useState<LocalePreference>(getLocalePreference());
  const [themePreference, setThemePreferenceState] = useState<ThemePreference>(readThemePreference);
  const [shownIds, setShownIds] = useState<string[]>([]);

  useEffect(() => setShownIds(readShownProviders(routes)), [routes]);

  function toggle(routeId: string) {
    const next = shownIds.includes(routeId)
      ? shownIds.filter((id) => id !== routeId)
      : [...shownIds, routeId];
    window.localStorage.setItem(DASHBOARD_KEY, JSON.stringify(next));
    setShownIds(next);
  }

  return (
    <>
      {/* 兩個都是頁面級偏好，各只有一個控制項，收成同一張卡裡的兩條橫幅。 */}
      <Card quiet className="prefstrips">
        {I18N_LANGUAGE_SELECTOR_ENABLED ? (
          <div className="prefstrip">
            <div className="prefstrip__copy">
              <Cap>{t("settings.language.title")}</Cap>
              <p className="note">{t("settings.language.blurb")}</p>
            </div>
            <select
              className="input"
              aria-label={t("settings.language.title")}
              value={localePreference}
              onChange={(event) => {
                const next = event.target.value as LocalePreference;
                setLocalePreferenceState(next);
                void setLocalePreference(next);
              }}
            >
              <option value="system">{t("settings.language.option.system")}</option>
              <option value="zh-TW">{t("settings.language.option.zh-TW")}</option>
              <option value="zh-CN">{t("settings.language.option.zh-CN")}</option>
              <option value="en">{t("settings.language.option.en")}</option>
              <option value="ja">{t("settings.language.option.ja")}</option>
            </select>
          </div>
        ) : null}
        <div className="prefstrip">
          <div className="prefstrip__copy">
            <Cap>{t("settings.theme.title")}</Cap>
            <p className="note">{t("settings.theme.blurb")}</p>
          </div>
          <Segment<ThemePreference>
            options={(["system", "light", "dark"] as const).map((value) => ({
              value,
              label: t(`settings.theme.option.${value}`),
            }))}
            value={themePreference}
            onChange={(next) => {
              setThemePreferenceState(next);
              setThemePreference(next);
            }}
          />
        </div>
      </Card>

      <Card>
        <Cap>{t("settings.page.dashboard.title")}</Cap>
        <p className="note">{t("settings.page.dashboard.note", { count: shownIds.length })}</p>
        <Rows>
          {routes.map((route) => (
            <Row key={route.id} label={route.name}>
              <label className="rowline">
                <input
                  type="checkbox"
                  checked={shownIds.includes(route.id)}
                  onChange={() => toggle(route.id)}
                />
                <span>
                  {route.enabled ? t("common.visible") : t("settings.page.dashboard.disabledVisible")}
                </span>
              </label>
            </Row>
          ))}
        </Rows>
      </Card>
    </>
  );
}
