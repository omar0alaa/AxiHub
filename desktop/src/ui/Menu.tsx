/**
 * Menus (DESIGN.md 8): paper, 12 px radius, --pop, 6 px padding, items 9 x 12 px, optional group headings.
 * Opens from its trigger's corner (scale .96, snappy). Arrow keys move, Escape closes and returns focus.
 */
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { springEl } from "../motion/spring";

export interface MenuItem {
  label: string;
  hint?: string;
  group?: string;
  disabled?: boolean;
  run: () => void;
}

export function useMenu() {
  const [state, setState] = useState<{ anchor: HTMLElement; items: MenuItem[] } | null>(null);
  const open = (anchor: HTMLElement, items: MenuItem[]) => setState({ anchor, items });
  const node = state ? <MenuView anchor={state.anchor} items={state.items} onClose={() => setState(null)} /> : null;
  return { open, node, isOpen: !!state };
}

function MenuView({ anchor, items, onClose }: { anchor: HTMLElement; items: MenuItem[]; onClose: () => void }) {
  const el = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const m = el.current;
    if (!m) return;
    const r = anchor.getBoundingClientRect();
    m.style.maxHeight = `${window.innerHeight - 24}px`;
    m.style.top = `${Math.max(8, Math.min(r.bottom + 6, window.innerHeight - m.offsetHeight - 8))}px`;
    m.style.left = `${Math.max(8, Math.min(r.right - m.offsetWidth, window.innerWidth - m.offsetWidth - 8))}px`;
    void springEl(m, { scale: 0.96, opacity: 0, y: -4 }, { preset: "snappy" }).to({ scale: 1, opacity: 1, y: 0 });
    m.querySelector<HTMLButtonElement>("button:not([disabled])")?.focus();
  }, [anchor]);
  useEffect(() => {
    const away = (e: PointerEvent) => {
      if (el.current && !el.current.contains(e.target as Node) && !anchor.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      const m = el.current;
      if (!m) return;
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        anchor.focus();
      } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const b = [...m.querySelectorAll<HTMLButtonElement>("button:not([disabled])")];
        const i = b.indexOf(document.activeElement as HTMLButtonElement);
        b[(i + (e.key === "ArrowDown" ? 1 : -1) + b.length) % b.length]?.focus();
      } else if (e.key === "Tab") onClose();
    };
    const t = window.setTimeout(() => document.addEventListener("pointerdown", away), 0);
    document.addEventListener("keydown", key, true);
    return () => {
      window.clearTimeout(t);
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", key, true);
    };
  }, [anchor, onClose]);
  const out: ReactNode[] = [];
  let group: string | undefined;
  items.forEach((it, i) => {
    if (it.group && it.group !== group) {
      group = it.group;
      out.push(<h3 key={`g${i}`}>{group}</h3>);
    }
    out.push(
      <button
        key={i}
        type="button"
        role="menuitem"
        disabled={it.disabled}
        onClick={() => {
          onClose();
          it.run();
        }}
      >
        {it.label}
        {it.hint ? <span className="hint">{it.hint}</span> : null}
      </button>,
    );
  });
  return createPortal(
    <div className="menu" role="menu" ref={el} style={{ overflowY: "auto" }}>
      {out}
    </div>,
    document.body,
  );
}
