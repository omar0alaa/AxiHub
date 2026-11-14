import { useEffect, useRef, type ReactNode } from "react";

/**
 * A modal built on <dialog>: the browser handles the focus trap, the inert
 * background and Escape. Used only where the decision needs protected focus
 * (an incoming pairing request, unpairing).
 */
export function Dialog({
  open,
  onCancel,
  labelledBy,
  describedBy,
  children,
  initialFocus,
}: {
  open: boolean;
  /** Escape, or the backdrop. */
  onCancel: () => void;
  labelledBy: string;
  describedBy?: string;
  children: ReactNode;
  /** Selector inside the dialog to focus when it opens. */
  initialFocus?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const cancelRef = useRef(onCancel);
  useEffect(() => {
    cancelRef.current = onCancel;
  }, [onCancel]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (open && !el.open) {
      el.showModal();
      if (initialFocus) el.querySelector<HTMLElement>(initialFocus)?.focus();
    } else if (!open && el.open) {
      el.close();
    }
  }, [open, initialFocus]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onCancelEvent = (e: Event) => {
      e.preventDefault();
      cancelRef.current();
    };
    el.addEventListener("cancel", onCancelEvent);
    return () => el.removeEventListener("cancel", onCancelEvent);
  }, []);

  return (
    <dialog
      ref={ref}
      className="dialog"
      aria-labelledby={labelledBy}
      aria-describedby={describedBy}
      onMouseDown={(e) => {
        // A press on the backdrop (the dialog element itself, outside its content) cancels.
        if (e.target === ref.current) cancelRef.current();
      }}
    >
      {open ? children : null}
    </dialog>
  );
}
