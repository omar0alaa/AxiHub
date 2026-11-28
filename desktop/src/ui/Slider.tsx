/**
 * A slider drawn from paper and accent, no gradients (spec/phase3.md 9): a 20 px hit area, a 4 px --paper-3
 * track, the filled part in the accent (a position) or --ink-2 (a volume), and a 14 px paper knob that appears
 * on hover, focus and drag. role=slider; arrow keys step 5%; dragging captures the pointer. `onChange` follows
 * the drag, `onCommit` gets the value let go of (and each key step). Without `onCommit` it only shows a value:
 * no knob, not focusable (a session that cannot seek).
 */
import { useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

export interface SliderProps {
  /** 0 to 1. */
  value: number;
  kind: "seek" | "vol";
  label: string;
  /** What a screen reader says: "1:13 of 3:45", "60%". */
  valueText: string;
  onChange?: (f: number) => void;
  onCommit?: (f: number) => void;
  className?: string;
}

const clamp = (f: number) => Math.max(0, Math.min(1, f));

export function Slider({ value, kind, label, valueText, onChange, onCommit, className }: SliderProps) {
  const ref = useRef<HTMLSpanElement>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const live = !!onCommit;
  const f = clamp(drag ?? value);
  const at = (e: PointerEvent) => {
    const r = ref.current!.getBoundingClientRect();
    return clamp((e.clientX - r.left) / Math.max(1, r.width));
  };
  const down = (e: PointerEvent<HTMLSpanElement>) => {
    if (!live || e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const v = at(e);
    setDrag(v);
    onChange?.(v);
  };
  const move = (e: PointerEvent<HTMLSpanElement>) => {
    if (drag === null) return;
    const v = at(e);
    setDrag(v);
    onChange?.(v);
  };
  const up = (e: PointerEvent<HTMLSpanElement>) => {
    if (drag === null) return;
    const v = at(e);
    setDrag(null);
    onCommit?.(v);
  };
  const key = (e: KeyboardEvent) => {
    if (!live) return;
    const step = e.key === "ArrowRight" || e.key === "ArrowUp" ? 0.05 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -0.05 : e.key === "Home" ? -1 : e.key === "End" ? 1 : 0;
    if (!step) return;
    e.preventDefault();
    const v = clamp(f + step);
    onChange?.(v);
    onCommit?.(v);
  };
  return (
    <span
      ref={ref}
      className={`sl sl--${kind}${live ? "" : " sl--fixed"}${drag !== null ? " is-drag" : ""}${className ? ` ${className}` : ""}`}
      role="slider"
      tabIndex={live ? 0 : -1}
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(f * 100)}
      aria-valuetext={valueText}
      aria-disabled={live ? undefined : true}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={() => setDrag(null)}
      onKeyDown={key}
    >
      <span className="sl-track">
        <i style={{ transform: `scaleX(${f.toFixed(4)})` }} />
      </span>
      {live ? <span className="sl-knob" style={{ left: `${(f * 100).toFixed(2)}%` }} /> : null}
    </span>
  );
}
