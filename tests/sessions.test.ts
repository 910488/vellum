import { describe, expect, it } from "vitest";
import {
  IDLE_AFTER_SECONDS,
  isLive,
  orderSessions,
  sessionLabel,
  sessionPercent,
  tightestSession,
} from "@/lib/sessions";
import type { SessionStatus } from "@/types";

const NOW = 1_800_000_000;

function s(patch: Partial<SessionStatus> = {}): SessionStatus {
  return {
    id: "abcdef0123456789",
    label: null,
    routeId: "grok-cli",
    provider: "Grok Build",
    model: "grok-4.5",
    usedTokens: 100_000,
    windowTokens: 500_000,
    compactThresholdPercent: 80,
    lastActivityAt: NOW - 60,
    ...patch,
  };
}

describe("sessionPercent", () => {
  it("視窗為 0 時回 0，不是 NaN 或 Infinity", () => {
    expect(sessionPercent(s({ windowTokens: 0 }))).toBe(0);
  });

  it("超過視窗時夾在 100", () => {
    expect(sessionPercent(s({ usedTokens: 900_000 }))).toBe(100);
  });
});

describe("isLive", () => {
  it("剛剛有動靜就是活躍", () => {
    expect(isLive(s({ lastActivityAt: NOW - 30 }), NOW)).toBe(true);
  });

  it("超過閒置門檻就不算活躍 —— 但不代表要隱藏它", () => {
    expect(isLive(s({ lastActivityAt: NOW - IDLE_AFTER_SECONDS - 1 }), NOW)).toBe(false);
  });
});

describe("tightestSession", () => {
  it("取距離門檻最近的，不是用量最高的", () => {
    /* 小視窗 70%（距門檻 10）比大視窗 75%（距門檻 5）用量高，
       但後者會先被壓縮 —— 這正是不能只看用量的原因 */
    const small = s({ id: "small", usedTokens: 70, windowTokens: 100 });
    const big = s({ id: "big", usedTokens: 750, windowTokens: 1_000 });
    expect(tightestSession([small, big])?.id).toBe("big");
  });

  it("沒有工作階段時回 null，不要編一個出來", () => {
    expect(tightestSession([])).toBeNull();
  });
});

describe("orderSessions", () => {
  it("活躍的排前面，閒置的排後面（不隱藏）", () => {
    const idle = s({ id: "idle", lastActivityAt: NOW - 9_999, usedTokens: 490_000 });
    const live = s({ id: "live", lastActivityAt: NOW - 10, usedTokens: 10_000 });
    const order = orderSessions([idle, live], NOW).map((x) => x.id);
    expect(order).toEqual(["live", "idle"]);
    expect(order).toHaveLength(2);
  });

  it("同樣活躍時，用量高的排前面", () => {
    const a = s({ id: "a", usedTokens: 10_000 });
    const b = s({ id: "b", usedTokens: 400_000 });
    expect(orderSessions([a, b], NOW).map((x) => x.id)).toEqual(["b", "a"]);
  });
});

describe("sessionLabel", () => {
  it("沒有 label 時用呼叫端提供的未命名文字，不顯示內部 id", () => {
    expect(sessionLabel(s(), "未命名工作階段")).toBe("未命名工作階段");
    /* 實機的 id 長這樣。它是內部識別，不應成為使用者可見的名稱。 */
    const thread = "01a079b3-33f3-7bb3-a4c9-e60261a5267d";
    expect(sessionLabel(s({ id: `codex:${thread}:${thread}` }), "未命名工作階段")).toBe("未命名工作階段");
  });

  it("有 label 就用 label", () => {
    expect(sessionLabel(s({ label: "vellum" }), "未命名工作階段")).toBe("vellum");
  });

  it("空白的 label 當成沒有", () => {
    expect(sessionLabel(s({ label: "   " }), "未命名工作階段")).toBe("未命名工作階段");
  });

  it("長聊天室名稱截短並保留省略號，讓各列對齊", () => {
    expect(
      sessionLabel(
        s({ label: "幫我仔細調查 Vellum 工作階段監看為甚麼失效" }),
        "未命名工作階段",
      ),
    ).toBe("幫我仔細調查 Vellum 工作…");
  });
});
