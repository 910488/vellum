import { useCallback, useEffect, useId, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { GateMeter, useGateDraft } from "@/components/GateMeter";
import { Btn, Card, Meter, Notice, State, Toggle } from "@/components/ui";
import { useLocaleFormat } from "@/i18n/useLocaleFormat";
import { api } from "@/lib/api";
import { claudeCodeApi, type ClaudeCodeGate, type ClaudeCodeStatus } from "@/lib/claudeCode";
import { codexWorkspaceLabel } from "@/lib/codexAccount";
import {
  accountQuotaWindowLabel, accountQuotaWindows, claudeWindowRemaining, isFiveHourQuota, isWeeklyQuota,
} from "@/lib/quota";
import { normalizeQuotaPool, quotaPoolAccounts } from "@/lib/quotaPool";
import { startVisiblePoll } from "@/lib/visiblePoll";
import type { CodexOAuthStatus, QuotaPoolSettings, QuotaPoolStatus, QuotaSnapshot } from "@/types";

interface Reading {
  key: string;
  label: string;
  remaining: number;
  resetAt: string | null;
  /** Weekly windows share one column, also for accounts that have no other. */
  weekly: boolean;
  /** The share of this window to keep, when it can be set. */
  gate?: {
    floor: number;
    label: string;
    read: (floor: number) => string;
    valueText: (floor: number) => string;
    disabled?: boolean;
    onSave: (floor: number) => Promise<void>;
  };
}

interface Choice {
  key: string;
  name: string;
  detail?: string;
  readings: Reading[];
  /** Shown where the readings would be, when there are none. */
  note?: string;
  current: boolean;
  /** Why this account cannot carry requests right now, if that is known. */
  reason?: string | null;
  /** Where the account stands when nothing is wrong with it. */
  standing?: string | null;
  disabled?: boolean;
  onUse: () => void;
}

function SwitcherReading({ reading: { label, remaining, resetAt, weekly, gate } }: { reading: Reading }) {
  const { resetLabel } = useLocaleFormat();
  const { floor, onInput, onCommit } = useGateDraft(gate?.floor ?? 0, gate?.onSave);
  const tone = remaining <= 10 ? "coral" : "default";
  const foot = [resetAt && resetLabel(resetAt), gate && floor > 0 && gate.read(floor)].filter(Boolean);
  return (
    <span className="switcher__reading" data-weekly={weekly || undefined}>
      <span className="switcher__window">{label}</span>
      <strong>{remaining}%</strong>
      {gate ? (
        <GateMeter percent={remaining} tone={tone} floor={floor} label={gate.label} valueText={gate.valueText(floor)}
          disabled={gate.disabled} onInput={onInput} onCommit={onCommit} />
      ) : <Meter percent={remaining} tone={tone} />}
      {/* A gated window always has this line, so setting a gate moves nothing. */}
      {foot.length || gate ? (
        <small>{foot.length ? foot.map((part) => <span key={String(part)}>{part}</span>) : "\u00a0"}</small>
      ) : null}
    </span>
  );
}

/** Same accounts, same choice: the caller keeps the object it already had. */
function sameStatus(a: CodexOAuthStatus | null, b: CodexOAuthStatus): boolean {
  return a !== null && JSON.stringify(a) === JSON.stringify(b);
}

/**
 * The two account choices, side by side, one click each.
 *
 * Everything else about an account (sign-in, pool order, resets) stays on the
 * Models page. This answers only "which account is carrying my requests, how
 * much is left on the others, and how much of it do I keep".
 */
export function AccountSwitcher({
  active,
  proxyRunning,
  refreshVersion = 0,
  onRefreshed,
  onChanged,
  onManage,
}: {
  active: boolean;
  proxyRunning: boolean;
  /** The page's refresh button. Only that asks the accounts for fresh usage. */
  refreshVersion?: number;
  onRefreshed?: () => void;
  onChanged?: () => void;
  onManage: () => void;
}) {
  const { t } = useTranslation();
  const groupId = useId();
  const [oauth, setOauth] = useState<CodexOAuthStatus | null>(null);
  const [pool, setPool] = useState<QuotaPoolStatus | null>(null);
  const [quotas, setQuotas] = useState<Record<string, QuotaSnapshot[]>>({});
  const [quotaFailed, setQuotaFailed] = useState<Record<string, boolean>>({});
  const [claude, setClaude] = useState<ClaudeCodeStatus | null>(null);
  const [claudeFailed, setClaudeFailed] = useState(false);
  const [switching, setSwitching] = useState<string | null>(null);
  const [openaiError, setOpenaiError] = useState<string | null>(null);
  const [claudeError, setClaudeError] = useState<string | null>(null);
  const mounted = useRef(false);
  /** Bumped by every write, so a poll that started before it cannot undo it. */
  const revision = useRef(0);

  const loadAccounts = useCallback(async () => {
    const generation = revision.current;
    const [nextOauth, nextPool, nextClaude] = await Promise.allSettled([
      api.getCodexOAuthStatus(),
      api.getCodexQuotaPool(),
      claudeCodeApi.status(),
    ]);
    if (!mounted.current || generation !== revision.current) return;
    if (nextOauth.status === "fulfilled") {
      setOauth((current) => sameStatus(current, nextOauth.value) ? current : nextOauth.value);
    }
    if (nextPool.status === "fulfilled") setPool(nextPool.value);
    if (nextClaude.status === "fulfilled") setClaude(nextClaude.value);
    setClaudeFailed(nextClaude.status === "rejected");
  }, []);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);

  useEffect(() => {
    if (!active) return;
    void loadAccounts();
    return startVisiblePoll({ active, intervalMs: 5000, load: loadAccounts });
  }, [active, loadAccounts]);

  const accountIds = (oauth?.accounts ?? []).map((account) => account.accountId).sort().join("\n");
  const loadQuotas = useCallback(async (force: boolean) => {
    const ids = accountIds ? accountIds.split("\n") : [];
    await Promise.all(ids.map(async (id) => {
      try {
        const windows = await api.getCodexOAuthAccountQuota(id, force);
        if (!mounted.current) return;
        setQuotas((current) => ({ ...current, [id]: windows }));
        setQuotaFailed((current) => ({ ...current, [id]: false }));
      } catch {
        // The last reading stays on screen; only an account that never had
        // one says that it could not be read.
        if (mounted.current) setQuotaFailed((current) => ({ ...current, [id]: true }));
      }
    }));
  }, [accountIds]);

  useEffect(() => {
    if (!active) return;
    void loadQuotas(false);
    return startVisiblePoll({ active, intervalMs: 300_000, load: () => loadQuotas(false) });
  }, [active, loadQuotas]);

  const latestLoadQuotas = useRef(loadQuotas);
  latestLoadQuotas.current = loadQuotas;
  const refreshed = useRef(onRefreshed);
  refreshed.current = onRefreshed;
  useEffect(() => {
    if (refreshVersion <= 0) return;
    void (async () => {
      const readClaude = async () => {
        const status = await claudeCodeApi.status();
        await Promise.allSettled(status.accounts.accounts
          .filter((account) => !account.reauthorizeRequired)
          .map((account) => claudeCodeApi.usage(account.id)));
      };
      await Promise.allSettled([latestLoadQuotas.current(true), readClaude()]);
      await loadAccounts();
      refreshed.current?.();
    })();
  }, [refreshVersion, loadAccounts]);

  /** One at a time, so each write starts from what the last one left. */
  const writes = useRef(Promise.resolve());
  function write(
    setError: (next: string | null) => void,
    failure: "accounts.failed" | "accounts.gateFailed",
    action: () => Promise<void>,
  ): Promise<void> {
    writes.current = writes.current.then(async () => {
      revision.current++;
      setError(null);
      try {
        await action();
        onChanged?.();
      } catch (cause) {
        if (mounted.current) setError(t(failure, { detail: String(cause) }));
      } finally {
        revision.current++;
        if (mounted.current) void loadAccounts();
      }
    });
    return writes.current;
  }

  async function act(key: string, setError: (next: string | null) => void, action: () => Promise<void>) {
    setSwitching(key);
    await write(setError, "accounts.failed", action);
    if (mounted.current) setSwitching(null);
  }

  /** Read before write: gates and order may have just changed on Models. */
  async function writePool(change: (settings: QuotaPoolSettings) => QuotaPoolSettings) {
    const [current, accounts] = await Promise.all([api.getCodexQuotaPool(), api.getCodexOAuthStatus()]);
    const { enabled, strategy, members } = change(normalizeQuotaPool(current, accounts.accounts));
    const next = await api.setCodexQuotaPool({ enabled, strategy, members });
    if (mounted.current) setPool(next);
  }

  const setRotation = (enabled: boolean) => writePool((settings) => ({ ...settings, enabled }));

  const saveOpenaiGate = (accountId: string, weeklyFloor: number) =>
    write(setOpenaiError, "accounts.gateFailed", () => writePool((settings) => ({
      ...settings,
      members: settings.members.map((member) =>
        member.accountId === accountId ? { ...member, weeklyFloor } : member),
    })));

  const saveClaudeGate = (accountId: string, key: keyof ClaudeCodeGate, floor: number) =>
    write(setClaudeError, "accounts.gateFailed", async () => {
      const stored = (await claudeCodeApi.status()).accounts.accounts
        .find((account) => account.id === accountId)?.gate;
      const next = await claudeCodeApi.setGate(accountId, {
        fiveHour: stored?.fiveHour ?? 0, sevenDay: stored?.sevenDay ?? 0, [key]: floor,
      });
      if (mounted.current) setClaude(next);
    });

  function chooseOpenai(accountId: string) {
    void act(`openai:${accountId}`, setOpenaiError, async () => {
      // The account is verified first, so a dead sign-in leaves rotation as it was.
      const next = await api.setDefaultCodexOAuthAccount(accountId);
      if (next.defaultAccountId !== accountId || next.selectionVerified !== true) {
        throw new Error(t("accounts.unverified"));
      }
      if (mounted.current) setOauth(next);
      if (pool?.enabled) await setRotation(false);
    });
  }

  function chooseClaude(accountId: string | null) {
    void act(`claude:${accountId ?? "original"}`, setClaudeError, async () => {
      const next = await claudeCodeApi.select(accountId);
      if (mounted.current) setClaude(next);
    });
  }

  const rotating = pool?.enabled ?? false;
  const entries = useMemo(
    () => quotaPoolAccounts(
      pool ?? { enabled: false, strategy: "rank", members: [] },
      oauth?.accounts ?? [],
      quotas,
    ),
    [pool, oauth, quotas],
  );
  const pooled = entries.filter((entry) => entry.member.inPool);
  const carrying = rotating && pooled.length > 0
    ? pool?.activeAccountId ?? null
    : oauth?.defaultAccountId ?? null;

  const openaiChoices: Choice[] = entries.map((entry) => {
    const { account, member } = entry;
    const name = account.email ?? `ChatGPT ${account.accountId.slice(0, 8)}`;
    // One account alone, or one outside a running pool, has nothing to hand over to.
    const gateable = rotating ? member.inPool : entries.length > 1;
    const readings: Reading[] = accountQuotaWindows(quotas[account.accountId] ?? []).map((window, index) => ({
      key: `${index}`,
      label: isFiveHourQuota(window) && !window.lunaReserve ? t("accounts.fiveHour")
        : isWeeklyQuota(window) ? t("accounts.week") : accountQuotaWindowLabel(window, t),
      remaining: window.remaining,
      resetAt: window.resetAt,
      weekly: isWeeklyQuota(window),
      gate: gateable && isWeeklyQuota(window) ? {
        floor: member.weeklyFloor,
        label: t("models.ui.pool.gateLabel", { account: name }),
        read: (floor) => t("models.ui.pool.gateRead", { floor }),
        valueText: (floor) => t("models.ui.pool.gateValue", { floor, left: window.remaining }),
        disabled: member.paused,
        onSave: (floor) => saveOpenaiGate(account.accountId, floor),
      } : undefined,
    }));
    const inRotation = rotating && pooled.length > 0;
    return {
      key: `openai:${account.accountId}`,
      name,
      detail: codexWorkspaceLabel(account),
      readings,
      note: t(quotaFailed[account.accountId] ? "models.ui.quota.failed" : "models.ui.quota.loading"),
      current: carrying === account.accountId,
      reason: inRotation && entry.member.inPool && entry.reason
        ? t(`models.ui.pool.reason.${entry.reason}`) : null,
      standing: inRotation
        ? t(entry.member.inPool ? "models.ui.pool.standby" : "models.ui.pool.outside") : null,
      onUse: () => chooseOpenai(account.accountId),
    };
  });

  const selected = claude?.accounts.selected ?? null;
  const claudeChoices: Choice[] = claude ? [
    {
      key: "claude:original",
      name: t("claudeCode.original"),
      readings: [],
      note: t("claudeCode.passThrough"),
      current: selected === null,
      onUse: () => chooseClaude(null),
    },
    ...claude.accounts.accounts.map((account) => ({
      key: `claude:${account.id}`,
      name: account.label,
      readings: (["fiveHour", "sevenDay"] as const).flatMap((key): Reading[] => {
        const window = account.usage?.[key];
        if (!window) return [];
        const remaining = claudeWindowRemaining(window);
        return [{
          key,
          label: t(key === "fiveHour" ? "accounts.fiveHour" : "accounts.week"),
          remaining,
          resetAt: window.resetsAt,
          weekly: key === "sevenDay",
          gate: account.reauthorizeRequired ? undefined : {
            floor: account.gate?.[key] ?? 0,
            label: t("claudeCode.gateLabel", { account: account.label, window: t(`claudeCode.${key}Name`) }),
            read: (floor) => t("claudeCode.gateRead", { floor }),
            valueText: (floor) => t("claudeCode.gateValue", { floor, left: remaining }),
            onSave: (floor) => saveClaudeGate(account.id, key, floor),
          },
        }];
      }),
      note: t(account.reauthorizeRequired ? "accounts.reauthorizeHint" : "claudeCode.usageNotLoaded"),
      current: selected === account.id,
      reason: account.reauthorizeRequired
        ? t("claudeCode.reauthorize")
        : account.gated ? t("claudeCode.atGate") : null,
      disabled: account.reauthorizeRequired,
      onUse: () => chooseClaude(account.id),
    })),
  ] : [];

  const renderChoices = (label: string, choices: Choice[]) => {
    const listId = `${groupId}-${label}`;
    return <ul className="switcher__list" role="radiogroup" aria-label={label}>
      {choices.map((choice, index) => {
        const pending = switching === choice.key;
        return (
          <li key={choice.key} role="none" className="switcher__item">
            <button
              type="button"
              role="radio"
              aria-checked={choice.current}
              aria-describedby={`${listId}-${index}`}
              className="switcher__row"
              disabled={switching !== null || choice.disabled}
              onClick={() => {
                // Under rotation the carrying account is only the latest pick,
                // so choosing it still means something: stay on it.
                if (!choice.current || (rotating && choice.key.startsWith("openai:"))) choice.onUse();
              }}
            >
              <span className="switcher__who">
                <span className="switcher__name">{choice.name}</span>
                {choice.detail ? <span className="switcher__detail">{choice.detail}</span> : null}
              </span>
              <span className="switcher__state">
                {pending ? <State tone="quiet" label={t("accounts.switching")} />
                  : choice.current ? <State tone="ok" label={t("accounts.inUse")} />
                  : choice.reason ? <State tone="warn" label={choice.reason} />
                  : <span className="switcher__use">{choice.standing ?? t("accounts.use")}</span>}
              </span>
            </button>
            <span className="switcher__readings" id={`${listId}-${index}`}>
              {choice.readings.length
                ? choice.readings.map((reading) => <SwitcherReading key={reading.key} reading={reading} />)
                : <small className="switcher__note">{choice.note}</small>}
            </span>
          </li>
        );
      })}
    </ul>;
  };

  return (
    <Card className="switcher">
      <section className="switcher__side" aria-label="ChatGPT">
        <div className="switcher__head">
          <h3>ChatGPT</h3>
          {openaiChoices.length > 1 || rotating ? (
            <span className="switcher__auto">
              <span aria-hidden="true">{t("accounts.auto")}</span>
              <Toggle
                checked={rotating}
                disabled={switching !== null || !pool}
                label={t("accounts.auto")}
                onChange={(next) => void act("openai:rotation", setOpenaiError, () => setRotation(next))}
              />
            </span>
          ) : null}
        </div>
        {openaiChoices.length ? renderChoices("ChatGPT", openaiChoices)
          : <p className="switcher__foot">{t(oauth ? "accounts.none" : "common.loading")}</p>}
        {openaiChoices.length && !proxyRunning ? <p className="switcher__foot">{t("accounts.routingOff")}</p>
          : rotating ? <p className="switcher__foot">{t(pooled.length ? "accounts.autoHint" : "accounts.autoEmpty")}</p>
          : openaiChoices.length > 1 && entries.some((entry) => entry.member.weeklyFloor > 0)
            ? <p className="switcher__foot">{t("accounts.gateNeedsPool")}</p>
          : null}
        {openaiError ? <Notice tone="error">{openaiError}</Notice> : null}
      </section>

      <section className="switcher__side" aria-label="Claude">
        <div className="switcher__head"><h3>Claude</h3></div>
        {claude ? renderChoices("Claude", claudeChoices)
          : <p className="switcher__foot">{t(claudeFailed ? "accounts.unreadable" : "common.loading")}</p>}
        {claude && !claude.running ? <p className="switcher__foot">{t("accounts.claudeOff")}</p> : null}
        {claudeError ? <Notice tone="error">{claudeError}</Notice> : null}
      </section>

      <div className="switcher__manage">
        <Btn mini soft onClick={onManage}>{t("accounts.manage")}</Btn>
      </div>
    </Card>
  );
}
