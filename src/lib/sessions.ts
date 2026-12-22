/**
 * 工作階段的解讀。純函式，畫面不自己算。
 *
 * 第一性原理：使用者同時開好幾個 Codex 視窗，每個視窗是**獨立的對話、
 * 獨立的上下文視窗**。所以「上下文用到哪」根本不是一個數字 ——
 * 跟額度一樣，重要的是**最先被壓縮的那一個**，不是平均。
 *
 * 每個工作階段只需要回答三件事，其餘都是除錯資訊：
 *   1. 快被壓縮了嗎  → 用量百分比與門檻
 *   2. 在燒誰的額度  → Provider 與模型
 *   3. 還活著嗎      → 最後活動時間
 */
import type { SessionStatus } from "@/types";

/** 超過這段時間沒有動靜就當成閒置。Codex 視窗開著不關很常見。 */
export const IDLE_AFTER_SECONDS = 15 * 60;

export function sessionPercent(session: SessionStatus): number {
  if (session.windowTokens <= 0) return 0;
  return Math.min(
    100,
    Math.max(0, Math.round((session.usedTokens / session.windowTokens) * 100)),
  );
}

/** 還在活動中嗎。不隱藏閒置的 —— 只是讓它安靜（見 .watch 的 data-serving）。 */
export function isLive(session: SessionStatus, nowSeconds: number): boolean {
  return nowSeconds - session.lastActivityAt <= IDLE_AFTER_SECONDS;
}

/**
 * 最先撞到壓縮門檻的那一個。
 *
 * 取「距離門檻最近」而不是「用量最高」：不同模型的視窗大小差很多，
 * 用量 90% 的小視窗可能比 60% 的大視窗更快被壓縮。
 * 沒有工作階段時回 null，畫面就說沒有，不編一個數字。
 */
export function tightestSession(sessions: SessionStatus[]): SessionStatus | null {
  let best: SessionStatus | null = null;
  let bestGap = Number.POSITIVE_INFINITY;
  for (const session of sessions) {
    const gap = session.compactThresholdPercent - sessionPercent(session);
    if (gap < bestGap) {
      bestGap = gap;
      best = session;
    }
  }
  return best;
}

/** 活躍的排前面，其次照用量高低。閒置的不隱藏，只是排後面。 */
export function orderSessions(
  sessions: SessionStatus[],
  nowSeconds: number,
): SessionStatus[] {
  return [...sessions].sort((a, b) => {
    const live = Number(isLive(b, nowSeconds)) - Number(isLive(a, nowSeconds));
    if (live !== 0) return live;
    return sessionPercent(b) - sessionPercent(a);
  });
}

/** 顯示名稱。沒有標題時使用呼叫端提供的本地化文字，不顯示內部 session id。 */
export function sessionLabel(session: SessionStatus, untitled: string): string {
  const label = session.label?.trim();
  if (!label) return untitled;
  const characters = Array.from(label);
  return characters.length > 16
    ? `${characters.slice(0, 16).join("")}…`
    : label;
}
