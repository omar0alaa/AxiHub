import { useCallback, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";

/**
 * A dropdown menu with keyboard support: arrows move, Home/End jump, Escape
 * closes and returns focus to the button. Positioned fixed so no scroll
 * container can clip it.
 */
export type MenuPosition = { top: number; left?: number; right?: number };

export function useMenu(align: "start" | "end" = "end") {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<MenuPosition | null>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const close = useCallback((refocus = true) => {
    setOpen(false);
    if (refocus) buttonRef.current?.focus();
  }, []);
  const toggle = useCallback(() => {
    const el = buttonRef.current;
    if (el) {
      const r = el.getBoundingClientRect();
      const top = r.bottom + 6;
      setPos(align === "end" ? { top, right: Math.max(8, window.innerWidth - r.right) } : { top, left: Math.max(8, r.left) });
    }
    setOpen((o) => !o);
  }, [align]);
  return { open, pos, toggle, buttonRef, close };
}

export function Menu({
  open,
  pos,
  anchor,
  onClose,
  label,
  children,
}: {
  open: boolean;
  pos: MenuPosition | null;
  anchor: RefObject<HTMLElement | null>;
  onClose: (refocus?: boolean) => void;
  label: string;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const items = () => [...(ref.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? [])];
    items()[0]?.focus();
    const onDown = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node) && !anchor.current?.contains(e.target as Node)) onClose(false);
    };
    const onKey = (e: KeyboardEvent) => {
      const list = items();
      const i = list.indexOf(document.activeElement as HTMLElement);
      if (e.key === "Escape") {
        e.preventDefault();
        onClose(true);
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        list[(i + 1) % list.length]?.focus();
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        list[(i - 1 + list.length) % list.length]?.focus();
      } else if (e.key === "Home") {
        e.preventDefault();
        list[0]?.focus();
      } else if (e.key === "End") {
        e.preventDefault();
        list[list.length - 1]?.focus();
      } else if (e.key === "Tab") {
        onClose(false);
      }
    };
    const onResize = () => onClose(false);
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    window.addEventListener("resize", onResize);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onResize);
    };
  }, [open, onClose, anchor]);

  if (!open) return null;
  return (
    <div ref={ref} className="menu" role="menu" aria-label={label} style={pos ?? { visibility: "hidden", top: 0 }}>
      {children}
    </div>
  );
}

export function MenuGroup({ label, children }: { label?: string; children: ReactNode }) {
  return (
    <div className="menu__group" role="group" aria-label={label}>
      {label ? (
        <div className="menu__label" aria-hidden="true">
          {label}
        </div>
      ) : null}
      {children}
    </div>
  );
}

export function MenuItem({
  onSelect,
  icon,
  checked,
  kind = "item",
  children,
}: {
  onSelect: () => void;
  icon?: ReactNode;
  /** For checkbox and radio items. */
  checked?: boolean;
  kind?: "item" | "checkbox" | "radio";
  children: ReactNode;
}) {
  const role = kind === "item" ? "menuitem" : kind === "checkbox" ? "menuitemcheckbox" : "menuitemradio";
  return (
    <button type="button" className="menu__item" role={role} aria-checked={kind === "item" ? undefined : !!checked} tabIndex={-1} onClick={onSelect}>
      {icon}
      {children}
    </button>
  );
}
