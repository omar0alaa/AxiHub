/**
 * The first time the main window is closed (spec/phase3.md 7.6): what should closing do? Keep running in the
 * tray (chosen by default) or quit. The shell asks (`shell_close_asked`) only while the choice is not made; the
 * answer is kept (Settings › This PC) and the window then closes that way. Esc and Cancel leave it open.
 */
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import "../styles/p3-more.css";
import { errorMessage } from "../api/contract";
import type { CloseAction } from "../api/shell";
import { useHubContext } from "../state/hub";
import { Btn } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { Icon } from "../ui/icons";
import { useToast } from "../ui/Toasts";

let open = false;
const listeners = new Set<() => void>();
const set = (v: boolean) => {
  open = v;
  for (const l of [...listeners]) l();
};

/** Opens the dialog (the shell's request, and the mock's review). */
export function askClose(): void {
  set(true);
}

const OPTIONS: { value: CloseAction; title: string; line: string; icon: "tray" | "power" }[] = [
  { value: "tray", title: "Keep running in the tray", line: "Open it again from the tray icon.", icon: "tray" },
  { value: "quit", title: "Quit AxiHub", line: "Your devices can’t reach this PC until you open it.", icon: "power" },
];

export function CloseDialog() {
  const { shell } = useHubContext();
  const toast = useToast();
  const isOpen = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => open,
  );
  const [choice, setChoice] = useState<CloseAction>("tray");
  const [busy, setBusy] = useState(false);
  const opts = useRef<(HTMLButtonElement | null)[]>([]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void shell.onCloseAsked(() => {
      setChoice("tray");
      askClose();
    }).then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [shell]);

  const done = async () => {
    setBusy(true);
    try {
      await shell.setCloseAction(choice, true);
      set(false);
      if (!shell.native) toast({ icon: choice === "tray" ? "tray" : "power", title: choice === "tray" ? "AxiHub is in the tray" : "AxiHub would quit now", text: choice === "tray" ? "Calls and messages still arrive here." : "In a browser preview it stays open.", timeout: 3500 });
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Couldn’t close the window", text: errorMessage(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={isOpen}
      className="dialog--close"
      title={
        <>
          <span className="cl-ic" aria-hidden="true">
            <Icon name="tray" size={24} />
          </span>
          Keep AxiHub running?
        </>
      }
      onEscape={() => set(false)}
      actions={
        <>
          <Btn onClick={() => set(false)}>Cancel</Btn>
          <Btn kind="primary" busy={busy} data-autofocus onClick={() => void done()}>
            Close the window
          </Btn>
        </>
      }
    >
      <p>With AxiHub in the tray, calls ring here and messages, copies and files keep arriving while the window is closed.</p>
      <div className="cl-opts" role="radiogroup" aria-label="When you close the window">
        {OPTIONS.map((o, i) => (
          <button
            key={o.value}
            ref={(el) => {
              opts.current[i] = el;
            }}
            className="cl-opt"
            type="button"
            role="radio"
            aria-checked={choice === o.value}
            tabIndex={choice === o.value ? 0 : -1}
            onClick={() => setChoice(o.value)}
            onKeyDown={(e) => {
              if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
              e.preventDefault();
              const next = OPTIONS[(i + 1) % OPTIONS.length]!;
              setChoice(next.value);
              opts.current[(i + 1) % OPTIONS.length]?.focus();
            }}
          >
            <Icon name={o.icon} size={20} />
            <span>
              <b>{o.title}</b>
              <span>{o.line}</span>
            </span>
          </button>
        ))}
      </div>
      <p className="fine">AxiHub asks this once. Change it any time in Settings › This PC.</p>
    </Dialog>
  );
}
