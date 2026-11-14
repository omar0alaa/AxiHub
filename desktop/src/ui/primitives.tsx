/** Small shared controls. One icon set (Lucide), one stroke weight. */
import { Laptop, LoaderCircle, Monitor, Smartphone, Tablet, type LucideProps } from "lucide-react";
import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";
import type { ConnectionState, DeviceType } from "../api/contract";
import { stateLabel } from "../lib/devices";

export const ICON_STROKE = 1.75;

export function DeviceIcon({ type, ...props }: { type: DeviceType } & LucideProps) {
  const Icon = { phone: Smartphone, tablet: Tablet, desktop: Monitor, laptop: Laptop }[type];
  return <Icon strokeWidth={ICON_STROKE} aria-hidden="true" {...props} />;
}

export function Lamp({
  state,
  onRail = false,
  large = false,
  label = true,
}: {
  state: ConnectionState;
  onRail?: boolean;
  large?: boolean;
  /** When false the lamp is decorative (its state is said in nearby text). */
  label?: boolean;
}) {
  const cls = ["lamp", onRail && "lamp--on-rail", large && "lamp--lg"].filter(Boolean).join(" ");
  return label ? (
    <span className={cls} data-state={state} role="img" aria-label={stateLabel(state)} />
  ) : (
    <span className={cls} data-state={state} aria-hidden="true" />
  );
}

type Variant = "default" | "primary" | "danger" | "danger-quiet" | "ghost";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: "sm" | "md" | "lg";
  icon?: ReactNode;
  iconOnly?: boolean;
  busy?: boolean;
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { variant = "default", size = "md", icon, iconOnly = false, busy = false, className, children, disabled, type = "button", ...rest },
  ref,
) {
  const cls = [
    "btn",
    variant !== "default" && `btn--${variant}`,
    size !== "md" && `btn--${size}`,
    iconOnly && "btn--icon",
    className,
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <button ref={ref} type={type} className={cls} disabled={disabled || busy} aria-busy={busy || undefined} {...rest}>
      {busy ? <LoaderCircle className="spin" aria-hidden="true" strokeWidth={ICON_STROKE} /> : icon}
      {iconOnly ? <span className="visually-hidden">{children}</span> : children}
    </button>
  );
});

export function Switch({
  checked,
  onChange,
  label,
  describedBy,
  disabled,
  id,
}: {
  checked: boolean;
  onChange: (next: boolean) => void;
  /** Accessible name; the visible label is usually next to it, pointed at by labelledBy. */
  label?: string;
  describedBy?: string;
  disabled?: boolean;
  id?: string;
}) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      className="switch"
      aria-checked={checked}
      aria-label={label}
      aria-describedby={describedBy}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    />
  );
}

export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: { value: T; label: string }[];
  onChange: (v: T) => void;
  label: string;
}) {
  const move = (dir: 1 | -1, from: number) => {
    const next = options[(from + dir + options.length) % options.length];
    if (next) onChange(next.value);
  };
  return (
    <div className="segmented" role="radiogroup" aria-label={label}>
      {options.map((o, i) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          tabIndex={o.value === value ? 0 : -1}
          onClick={() => onChange(o.value)}
          onKeyDown={(e) => {
            if (e.key === "ArrowRight" || e.key === "ArrowDown") {
              e.preventDefault();
              move(1, i);
              (e.currentTarget.parentElement?.children[(i + 1) % options.length] as HTMLElement | undefined)?.focus();
            } else if (e.key === "ArrowLeft" || e.key === "ArrowUp") {
              e.preventDefault();
              move(-1, i);
              (e.currentTarget.parentElement?.children[(i - 1 + options.length) % options.length] as HTMLElement | undefined)?.focus();
            }
          }}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

/** The AxiHub mark: four peers, every one joined to every other. One is lit. */
export function Mark({ size = 24, title, lit = true }: { size?: number; title?: string; /** The lamp node; off when the hub is not running. */ lit?: boolean }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" role={title ? "img" : undefined} aria-label={title} aria-hidden={title ? undefined : true}>
      <g stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" opacity="0.9">
        <path d="M16 5 L27 16 L16 27 L5 16 Z" fill="none" />
        <path d="M16 5 L16 27 M5 16 L27 16" />
      </g>
      <circle cx="16" cy="5" r="3.2" fill="currentColor" />
      <circle cx="5" cy="16" r="3.2" fill="currentColor" />
      <circle cx="16" cy="27" r="3.2" fill="currentColor" />
      <circle cx="27" cy="16" r="3.4" fill={lit ? "var(--live-on-rail)" : "currentColor"} opacity={lit ? 1 : 0.35} />
    </svg>
  );
}
