import type { VellumUpdateState } from "@/components/VellumUpdate";
import type { UpdatePhase, UpdateStatusSnapshot } from "@/types";

/**
 * 把後端的更新階段翻成畫面上的一個狀態。
 *
 * 判斷順序就是使用者最需要知道的順序：不能自動更新 > 已排定重啟 >
 * 正在下載 > 正在檢查 > 等重啟 > 失敗 > 有新版 > 最新。
 */
const DOWNLOADING: UpdatePhase[] = ["downloading", "verifying"];
const READY: UpdatePhase[] = ["staged", "waitingForRestart"];
const BROKEN: UpdatePhase[] = ["failed", "blocked"];

export function vellumUpdateState(
  snapshot: UpdateStatusSnapshot,
  local: { checking: boolean },
): VellumUpdateState {
  const { desktop } = snapshot;
  if (!snapshot.liveAutoUpdate) return { kind: "unsigned" };
  if (desktop.phase === "failed" && desktop.failureReason === "desktopInstallIncomplete") {
    return { kind: "failed", version: desktop.stagedVersion ?? desktop.targetVersion, reason: desktop.failureReason };
  }
  if (desktop.phase === "applying" || desktop.phase === "validating") {
    return { kind: "installing", version: desktop.stagedVersion ?? desktop.targetVersion ?? desktop.currentVersion };
  }

  const schedule = snapshot.restartSchedule;
  if (schedule) {
    return {
      kind: "scheduled",
      version: schedule.version ?? desktop.stagedVersion ?? desktop.targetVersion ?? desktop.currentVersion,
      turns: schedule.openTurns,
      requests: schedule.activeRequests,
    };
  }

  if (DOWNLOADING.includes(desktop.phase)) {
    const { downloadBytes: bytes, downloadTotal: total } = desktop;
    return {
      kind: "downloading",
      version: desktop.targetVersion ?? "",
      percent: total > 0 ? Math.min(100, (bytes / total) * 100) : 0,
      bytes,
      total,
    };
  }

  if (local.checking || desktop.phase === "checking") return { kind: "checking" };

  if (READY.includes(desktop.phase)) {
    return { kind: "ready", version: desktop.stagedVersion ?? desktop.targetVersion ?? "" };
  }

  if (BROKEN.includes(desktop.phase)) {
    return { kind: "failed", version: desktop.targetVersion, reason: desktop.failureReason ?? "unknown" };
  }

  if (desktop.phase === "available" && desktop.availableVersion) {
    return { kind: "available", version: desktop.availableVersion };
  }

  if (desktop.phase === "applied") return { kind: "updated", version: desktop.currentVersion };

  return {
    kind: "current",
    checkedAt: snapshot.checkedAt ? new Date(snapshot.checkedAt * 1000).toISOString() : null,
  };
}

/** Automatic updates is one switch over the backend's check + download pair. */
export function autoUpdateOn(snapshot: UpdateStatusSnapshot): boolean {
  return snapshot.preferences.autoCheck && snapshot.preferences.autoDownload;
}
