import { CircleAlert, CircleCheck, X } from "lucide-react";
import { createContext, useCallback, useContext, useMemo, useRef, useState, type ReactNode } from "react";
import { ICON_STROKE } from "./primitives";

export interface ToastInput {
  title: string;
  text?: string;
  tone?: "info" | "error";
  action?: { label: string; run: () => void };
  /** How long it stays, in ms (default 5.5 s). Something the user may want to act on stays longer. */
  duration?: number;
}

interface ToastItem extends ToastInput {
  id: number;
}

const ToastContext = createContext<(t: ToastInput) => void>(() => {});

export function useToast() {
  return useContext(ToastContext);
}

const TOAST_MS = 5500;

export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const nextId = useRef(1);

  const dismiss = useCallback((id: number) => setItems((list) => list.filter((t) => t.id !== id)), []);
  const push = useCallback(
    (t: ToastInput) => {
      const id = nextId.current++;
      setItems((list) => [...list.slice(-2), { ...t, id }]);
      setTimeout(() => dismiss(id), t.duration ?? TOAST_MS);
    },
    [dismiss],
  );
  const value = useMemo(() => push, [push]);

  return (
    <ToastContext.Provider value={value}>
      {children}
      <div className="toasts" role="status" aria-live="polite">
        {items.map((t) => {
          const Icon = t.tone === "error" ? CircleAlert : CircleCheck;
          return (
            <div key={t.id} className="toast" data-tone={t.tone ?? "info"}>
              <Icon className="toast__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
              <div className="toast__body">
                <p className="toast__title">{t.title}</p>
                {t.text ? <p className="toast__text">{t.text}</p> : null}
                {t.action ? (
                  <div>
                    <button
                      type="button"
                      className="btn btn--sm"
                      onClick={() => {
                        t.action?.run();
                        dismiss(t.id);
                      }}
                    >
                      {t.action.label}
                    </button>
                  </div>
                ) : null}
              </div>
              <button type="button" className="btn btn--ghost btn--icon btn--sm" onClick={() => dismiss(t.id)}>
                <X strokeWidth={ICON_STROKE} aria-hidden="true" />
                <span className="visually-hidden">Dismiss</span>
              </button>
            </div>
          );
        })}
      </div>
    </ToastContext.Provider>
  );
}
