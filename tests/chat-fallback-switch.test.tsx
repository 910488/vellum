import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "i18next";
import "@/i18n";
import { APP_LOCALES } from "@/i18n/locale";
import { api } from "@/lib/api";
import { Models } from "@/screens/Models";

const t = (key: string, options?: Record<string, unknown>) => i18n.t(key, options);
/** What Vellum has stored; the screen only shows it. */
let stored: boolean;

function openModels(poolOn: boolean) {
  vi.spyOn(api, "getCodexQuotaPool").mockResolvedValue({
    enabled: poolOn, strategy: "rank", members: [], activeAccountId: null,
  });
  render(<Models onChanged={() => {}} refreshVersion={0} onRefreshComplete={() => {}} />);
}

const chatSwitch = () => screen.getByRole<HTMLButtonElement>("switch", { name: t("models.ui.chatFallback.title") });
const isOn = () => chatSwitch().getAttribute("aria-checked") === "true";

describe("the chat fallback switch", () => {
  beforeAll(async () => {
    await i18n.changeLanguage("zh-TW");
  });

  beforeEach(() => {
    stored = false;
    vi.spyOn(api, "getChatFallbackSettings").mockImplementation(async () => ({ enabled: stored }));
    vi.spyOn(api, "setChatFallbackSettings").mockImplementation(async ({ enabled }) => ({ enabled: stored = enabled }));
  });

  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("starts off and stores what the user picks", async () => {
    openModels(true);
    await waitFor(() => expect(chatSwitch().disabled).toBe(false));
    expect(isOn()).toBe(false);
    screen.getByText(t("models.ui.chatFallback.hint"));

    fireEvent.click(chatSwitch());
    expect(isOn()).toBe(true);
    await waitFor(() => expect(chatSwitch().disabled).toBe(false));
    expect(stored).toBe(true);

    fireEvent.click(chatSwitch());
    await waitFor(() => expect(stored).toBe(false));
    expect(isOn()).toBe(false);
  });

  it("cannot be used while the quota pool is off, and says why", async () => {
    stored = true;
    openModels(false);
    await screen.findByText(t("models.ui.chatFallback.needsPool"));
    // The stored choice stays visible, so turning the pool on is no surprise.
    await waitFor(() => expect(isOn()).toBe(true));
    expect(chatSwitch().disabled).toBe(true);
    fireEvent.click(chatSwitch());
    expect(api.setChatFallbackSettings).not.toHaveBeenCalled();
  });

  it("returns to the stored choice when saving fails", async () => {
    vi.mocked(api.setChatFallbackSettings).mockRejectedValue(new Error("the settings file is read-only"));
    openModels(true);
    await waitFor(() => expect(chatSwitch().disabled).toBe(false));
    fireEvent.click(chatSwitch());
    await screen.findByText(t("models.ui.chatFallback.saveFailed", { detail: "Error: the settings file is read-only" }));
    await waitFor(() => expect(chatSwitch().disabled).toBe(false));
    expect(isOn()).toBe(false);
  });

  it("stays unusable when its setting cannot be read", async () => {
    vi.mocked(api.getChatFallbackSettings).mockRejectedValue(new Error("unavailable"));
    openModels(true);
    await screen.findByText(t("models.ui.chatFallback.hint"));
    expect(chatSwitch().disabled).toBe(true);
  });

  it("has its own wording in every language", () => {
    const titles = APP_LOCALES.map((locale) => i18n.getFixedT(locale)("models.ui.chatFallback.title"));
    expect(new Set(titles).size).toBe(APP_LOCALES.length);
  });
});
