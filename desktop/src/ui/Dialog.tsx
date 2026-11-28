/**
 * Dialogs (DESIGN.md 8; desktop-more.md "All dialogs"): a decision someone is waiting for. On the scrim,
 * 22 px radius, max 440 px. Enters from scale .96 with the smooth spring, leaves to .98 and fades (snappy).
 * Escape runs `onEscape` (decline, stop). Tab is trapped; focus goes to the primary action and returns to
 * where it was on close. Labelled by its title.
 */
import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { springEl } from "../motion/spring";

export interface DialogProps {
  open: boolean;
  title: ReactNode;
  /** Escape and a click on the scrim. */
  onEscape?: () => void;
  children?: ReactNode;
  /** Above the title (a drawn device, the bell). */
  illus?: ReactNode;
  actions?: ReactNode;
  className?: string;
}

const FOCUSABLE = 'button:not([disabled]), input:not([disabled]), textarea:not([disabled]), select:not([disabled]), a[href], [tabindex="0"]';

export function Dialog({ open, title, onEscape, children, illus, actions, className }: DialogProps) {
  const [mounted, setMounted] = useState(open);
  if (open && !mounted) setMounted(true);
  const card = useRef<HTMLDivElement>(null);
  const scrim = useRef<HTMLDivElement>(null);
  const back = useRef<Element | null>(null);
  const id = useId();
  const escRef = useRef(onEscape);
  useEffect(() => {
    escRef.current = onEscape;
  });

  useLayoutEffect(() => {
    if (!mounted) return;
    const c = card.current;
    const s = scrim.current;
    if (!c || !s) return;
    if (open) {
      back.current = document.activeElement;
      s.classList.remove("on");
      requestAnimationFrame(() => s.classList.add("on"));
      const sp = springEl(c, { scale: 0.96, opacity: 0, y: 8 }, { preset: "smooth" });
      sp.jump({ scale: 0.96, opacity: 0, y: 8 });
      void sp.to({ scale: 1, opacity: 1, y: 0 });
      const first = c.querySelector<HTMLElement>("[data-autofocus]") ?? c.querySelector<HTMLElement>(".actrow .btn--primary:not([disabled])") ?? c.querySelector<HTMLElement>(FOCUSABLE);
      first?.focus({ preventScroll: true });
    } else {
      s.classList.remove("on");
      void springEl(c, {}, { preset: "snappy" })
        .to({ opacity: 0, scale: 0.98 }, { preset: "snappy" })
        .then(() => setMounted(false));
      const b = back.current as HTMLElement | null;
      if (b && document.contains(b)) b.focus({ preventScroll: true });
    }
  }, [open, mounted]);

  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => {
      const c = card.current;
      if (!c) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        escRef.current?.();
      } else if (e.key === "Tab") {
        const f = [...c.querySelectorAll<HTMLElement>(FOCUSABLE)];
        if (!f.length) return;
        const i = f.indexOf(document.activeElement as HTMLElement);
        if (e.shiftKey && i <= 0) {
          e.preventDefault();
          f[f.length - 1]!.focus();
        } else if (!e.shiftKey && i === f.length - 1) {
          e.preventDefault();
          f[0]!.focus();
        }
      }
    };
    document.addEventListener("keydown", key, true);
    return () => document.removeEventListener("keydown", key, true);
  }, [open]);

  if (!mounted) return null;
  return createPortal(
    <div className="scrim" ref={scrim} role="presentation" onMouseDown={(e) => e.target === e.currentTarget && escRef.current?.()}>
      <div className={`dialog${className ? ` ${className}` : ""}`} role="dialog" aria-modal="true" aria-labelledby={id} ref={card}>
        {illus ? <div className="dlg-illus">{illus}</div> : null}
        <h2 id={id}>{title}</h2>
        {children}
        {actions ? <div className="actrow">{actions}</div> : null}
      </div>
    </div>,
    document.body,
  );
}
