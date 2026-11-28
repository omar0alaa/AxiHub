/**
 * Toasts (DESIGN.md 8; desktop-more.md "Prompts and toasts"): something that arrived and may need a click.
 * Bottom right (bottom centre, 72 px up, below 640 px), at most 440 px, an icon tile, a title and one line,
 * up to two actions and a close button. They arrive from 24 px below with the bouncy spring and leave by
 * fading 8 px down (snappy). Timers pause on hover; a toast with `timeout: 0` stays until acted on.
 */
import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { springEl } from "../motion/spring";
import { Icon, type IconName } from "./icons";

export interface ToastAction {
  label: string;
  primary?: boolean;
  run?: () => void;
}

export interface ToastOptions {
  /** Replaces a toast with the same id that is still showing. */
  id?: string;
  icon?: IconName;
  title: string;
  text?: string;
  /** Let the text wrap instead of ending with an ellipsis. */
  wrap?: boolean;
  /** A failure: danger tile, announced assertively. */
  bad?: boolean;
  /** Announced assertively without being a failure (a device ringing). */
  urgent?: boolean;
  acts?: ToastAction[];
  /** ms; 0 keeps it until it is closed or acted on. Default 6000 (8000 with actions). */
  timeout?: number;
}

interface Entry extends ToastOptions {
  key: number;
  leaving: boolean;
}

type ToastFn = (o: ToastOptions) => () => void;

const Ctx = createContext<{ toast: ToastFn; dismiss: (id: string) => void } | null>(null);

export function useToast(): ToastFn {
  const c = useContext(Ctx);
  if (!c) throw new Error("useToast must be used inside <ToastProvider>");
  return c.toast;
}

export function useDismissToast(): (id: string) => void {
  const c = useContext(Ctx);
  if (!c) throw new Error("useDismissToast must be used inside <ToastProvider>");
  return c.dismiss;
}

let counter = 0;

export function ToastProvider({ children }: { children: ReactNode }) {
  const [list, setList] = useState<Entry[]>([]);
  const close = useCallback((key: number) => setList((l) => l.map((t) => (t.key === key ? { ...t, leaving: true } : t))), []);
  const remove = useCallback((key: number) => setList((l) => l.filter((t) => t.key !== key)), []);
  const toast = useCallback<ToastFn>(
    (o) => {
      const key = ++counter;
      setList((l) => {
        const rest = o.id ? l.map((t) => (t.id === o.id && !t.leaving ? { ...t, leaving: true } : t)) : l;
        return [...rest, { ...o, key, leaving: false }].slice(-5);
      });
      return () => close(key);
    },
    [close],
  );
  const dismiss = useCallback((id: string) => setList((l) => l.map((t) => (t.id === id ? { ...t, leaving: true } : t))), []);
  const value = useMemo(() => ({ toast, dismiss }), [toast, dismiss]);
  return (
    <Ctx.Provider value={value}>
      {children}
      <div className="toasts" aria-live="polite">
        {list.map((t) => (
          <ToastView key={t.key} t={t} onClose={() => close(t.key)} onGone={() => remove(t.key)} />
        ))}
      </div>
    </Ctx.Provider>
  );
}

function ToastView({ t, onClose, onGone }: { t: Entry; onClose: () => void; onGone: () => void }) {
  const el = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
  const timeout = t.timeout ?? (t.acts?.length ? 8000 : 6000);
  const arm = useCallback(() => {
    window.clearTimeout(timer.current);
    if (timeout > 0) timer.current = window.setTimeout(onClose, timeout);
  }, [timeout, onClose]);
  useLayoutEffect(() => {
    const e = el.current;
    if (!e) return;
    void springEl(e, { y: 24, opacity: 0, scale: 0.98 }, { preset: "bouncy" }).to({ y: 0, opacity: 1, scale: 1 });
  }, []);
  useEffect(() => {
    arm();
    return () => window.clearTimeout(timer.current);
  }, [arm]);
  useEffect(() => {
    if (!t.leaving) return;
    const e = el.current;
    window.clearTimeout(timer.current);
    if (!e) {
      onGone();
      return;
    }
    void springEl(e, {}, { preset: "snappy" })
      .to({ opacity: 0, y: 8 }, { preset: "snappy" })
      .then(onGone);
  }, [t.leaving, onGone]);
  return (
    <div
      ref={el}
      className={`toast${t.bad ? " bad" : ""}${t.acts?.length ? " has-acts" : ""}${(t.acts ?? []).reduce((n, a) => n + a.label.length, 0) > 14 ? " acts-below" : ""}`}
      role={t.bad || t.urgent ? "alert" : "status"}
      onMouseEnter={() => window.clearTimeout(timer.current)}
      onMouseLeave={arm}
    >
      <span className="ti">
        <Icon name={t.icon ?? (t.bad ? "warn" : "check")} size={20} />
      </span>
      <div className="tx">
        <b>{t.title}</b>
        {t.text ? <span className={t.wrap ? "wrap" : undefined}>{t.text}</span> : null}
      </div>
      {t.acts?.length ? (
        <span className="acts2">
          {t.acts.map((a) => (
            <button
              key={a.label}
              type="button"
              className={`btn btn--sm ${a.primary ? "btn--primary" : "btn--sunk"}`}
              onClick={() => {
                a.run?.();
                onClose();
              }}
            >
              {a.label}
            </button>
          ))}
        </span>
      ) : null}
      <button type="button" className="ibtn" aria-label="Close" onClick={onClose}>
        <Icon name="x" size={18} />
      </button>
    </div>
  );
}
