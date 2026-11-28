/**
 * Components (DESIGN.md section 8): pill buttons, icon buttons, the switch, the segmented control with its
 * sliding thumb, the small segmented control for rows, and fields.
 */
import { forwardRef, useCallback, useLayoutEffect, useRef, type ButtonHTMLAttributes, type KeyboardEvent, type ReactNode } from "react";
import { springEl } from "../motion/spring";
import { Icon, type IconName } from "./icons";

type BtnKind = "primary" | "quiet" | "sunk" | "danger" | "dq";

export interface BtnProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  kind?: BtnKind;
  size?: "sm" | "lg";
  icon?: IconName;
  iconSize?: number;
  busy?: boolean;
  /** Why it is disabled: shown as its tooltip (DESIGN.md: "disabled ... reason in title"). */
  why?: string | null;
}

export const Btn = forwardRef<HTMLButtonElement, BtnProps>(function Btn({ kind, size, icon, iconSize, busy, why, className, children, disabled, title, type, ...rest }, ref) {
  const cls = ["btn", kind ? `btn--${kind}` : "", size ? `btn--${size}` : "", busy ? "is-busy" : "", className ?? ""].filter(Boolean).join(" ");
  return (
    <button ref={ref} type={type ?? "button"} className={cls} disabled={disabled || busy} title={disabled && why ? why : title} aria-busy={busy || undefined} {...rest}>
      {busy ? <span className="spin" aria-hidden="true" /> : icon ? <Icon name={icon} size={iconSize ?? (size === "sm" ? 16 : 18)} /> : null}
      {children}
    </button>
  );
});

export interface IBtnProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  icon: IconName;
  label: string;
  size?: number;
}

export const IBtn = forwardRef<HTMLButtonElement, IBtnProps>(function IBtn({ icon, label, size = 20, className, type, title, ...rest }, ref) {
  return (
    <button ref={ref} type={type ?? "button"} className={`ibtn${className ? ` ${className}` : ""}`} aria-label={label} title={title ?? label} {...rest}>
      <Icon name={icon} size={size} />
    </button>
  );
});

/** A switch (44 x 26, role=switch). Its accessible name is the row's title. */
export function Switch({ on, label, onChange, disabled, id }: { on: boolean; label: string; onChange: (on: boolean) => void; disabled?: boolean; id?: string }) {
  return <button type="button" id={id} className="sw" role="switch" aria-checked={on} aria-label={label} disabled={disabled} onClick={() => onChange(!on)} />;
}

export interface SegOption<T extends string> {
  value: T;
  label: string;
  icon?: IconName;
}

function arrowMove<T extends string>(e: KeyboardEvent, options: readonly SegOption<T>[], value: T, pick: (v: T) => void, root: HTMLElement | null) {
  if (e.key !== "ArrowLeft" && e.key !== "ArrowRight" && e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
  e.preventDefault();
  const i = options.findIndex((o) => o.value === value);
  const step = e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 1;
  const next = options[(i + step + options.length) % options.length]!;
  pick(next.value);
  requestAnimationFrame(() => root?.querySelector<HTMLButtonElement>(`[data-v="${next.value}"]`)?.focus());
}

/**
 * The segmented control (Touch | Mouse): a paper thumb that slides with the snappy spring. A radiogroup;
 * arrow keys move the choice (the first move animates, repeats do not need to).
 */
export function Segmented<T extends string>({ options, value, onChange, label, disabled }: { options: readonly SegOption<T>[]; value: T; onChange: (v: T) => void; label: string; disabled?: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  const thumb = useRef<HTMLSpanElement>(null);
  const placed = useRef(false);
  const place = useCallback(() => {
    const r = root.current;
    const t = thumb.current;
    if (!r || !t) return;
    const on = r.querySelector<HTMLButtonElement>(`[data-v="${value}"]`);
    if (!on) return;
    t.style.width = `${on.offsetWidth}px`;
    const x = on.offsetLeft;
    const s = springEl(t, { x }, { preset: "snappy" });
    if (!placed.current) {
      s.jump({ x });
      placed.current = true;
    } else void s.to({ x });
  }, [value]);
  useLayoutEffect(() => {
    place();
    const r = root.current;
    if (!r) return;
    const ro = new ResizeObserver(() => {
      placed.current = false;
      place();
    });
    ro.observe(r);
    return () => ro.disconnect();
  }, [place]);
  return (
    <div className="seg" role="radiogroup" aria-label={label} ref={root} onKeyDown={(e) => !disabled && arrowMove(e, options, value, onChange, root.current)}>
      <span className="thumb" ref={thumb} aria-hidden="true" />
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          data-v={o.value}
          aria-checked={o.value === value}
          tabIndex={o.value === value ? 0 : -1}
          disabled={disabled}
          onClick={() => onChange(o.value)}
        >
          {o.icon ? <Icon name={o.icon} size={18} /> : null}
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** The small segmented control for settings rows and lists (no moving thumb). */
export function Seg3<T extends string>({ options, value, onChange, label, disabled }: { options: readonly SegOption<T>[]; value: T | null; onChange: (v: T) => void; label: string; disabled?: boolean }) {
  const root = useRef<HTMLSpanElement>(null);
  return (
    <span className="seg3" role="radiogroup" aria-label={label} ref={root} onKeyDown={(e) => !disabled && value !== null && arrowMove(e, options, value, onChange, root.current)}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          data-v={o.value}
          aria-checked={o.value === value}
          tabIndex={o.value === value || (value === null && o === options[0]) ? 0 : -1}
          disabled={disabled}
          onClick={() => onChange(o.value)}
        >
          {o.icon ? <Icon name={o.icon} size={15} /> : null}
          {o.label}
        </button>
      ))}
    </span>
  );
}

/** A row in Settings: title and a muted sentence on the left, the control on the right. */
export function SRow({ title, desc, children, stack, sw }: { title: ReactNode; desc?: ReactNode; children?: ReactNode; stack?: boolean; sw?: boolean }) {
  return (
    <div className={`srow${stack ? " stack" : ""}${sw ? " sw-row" : ""}`}>
      <div className="lb">
        <b>{title}</b>
        {desc ? <span>{desc}</span> : null}
      </div>
      <div className="ctl">{children}</div>
    </div>
  );
}
