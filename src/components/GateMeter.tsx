/**
 * 額度量條上那一道拖得動的閘門。模型頁的兩份帳號清單與現況頁共用這一個，
 * 三處的手感才會一樣。
 */
import { useRef, useState } from "react";
import { Meter } from "@/components/ui";

/**
 * 拖曳中的閘門只存在畫面上，放開才存檔。
 *
 * 存檔還沒回來之前，畫面停在使用者放開的位置：一放手就先退回舊值的話，
 * 看起來就是「拖了沒用」。存不成才退回 —— 原因由 `onSave` 那一邊說。
 */
export function useGateDraft(saved: number, onSave?: (floor: number) => Promise<void>) {
  const [draft, setDraft] = useState<number | null>(null);
  /** 使用者最後放開的位置。存檔途中又拖了一次，就接著存新的那一個。 */
  const wanted = useRef(saved);
  const saving = useRef(false);

  async function onCommit(next: number) {
    wanted.current = next;
    if (saving.current) return;
    let stored = saved;
    saving.current = true;
    try {
      while (wanted.current !== stored) {
        const floor = wanted.current;
        await onSave?.(floor);
        stored = floor;
      }
    } catch {
      /* Reported by onSave; the bar goes back to the stored gate. */
    } finally {
      saving.current = false;
      const settled = wanted.current;
      // Already being dragged somewhere else again: leave that on screen.
      setDraft((current) => (current === settled ? null : current));
    }
  }

  return { floor: draft ?? saved, onInput: setDraft, onCommit: (next: number) => void onCommit(next) };
}

export function GateMeter({
  percent,
  tone,
  floor,
  label,
  valueText,
  disabled = false,
  onInput,
  onCommit,
}: {
  percent: number;
  tone?: "default" | "honey" | "coral";
  floor: number;
  label: string;
  valueText: string;
  disabled?: boolean;
  /** 拖曳途中。只更新畫面。 */
  onInput: (floor: number) => void;
  /** 放開、離開或按完鍵。 */
  onCommit: (floor: number) => void;
}) {
  const over = floor > 0 && floor >= percent;
  return (
    <span className={`acct__gate${over ? " acct__gate--over" : ""}${disabled ? " acct__gate--locked" : ""}`}>
      <Meter percent={percent} tone={tone} markAt={floor} />
      <span className="acct__gate-keep" style={{ width: `${floor}%` }} />
      <input
        className="acct__gate-input"
        type="range"
        min="0"
        max="100"
        step="1"
        value={floor}
        disabled={disabled}
        title={valueText}
        aria-label={label}
        aria-valuetext={valueText}
        onChange={(event) => onInput(Number(event.currentTarget.value))}
        onPointerUp={(event) => onCommit(Number(event.currentTarget.value))}
        onKeyUp={(event) => onCommit(Number(event.currentTarget.value))}
        onBlur={(event) => onCommit(Number(event.currentTarget.value))}
      />
      <span className="acct__gate-focus" />
    </span>
  );
}
