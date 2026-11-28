/**
 * Files dragged from Explorer or the file manager onto a device (DESIGN.md 7.5 and the hard-to-build table):
 * the shell reports the system's drag with a position, which is hit-tested against the device objects (and
 * the device page's drop tray). The system draws its own drag image, so AxiHub draws no second card: the
 * targets react instead (devices that can receive lift and say "Drop to send", the one under the pointer
 * lifts higher and says "Release to send", the others say why not), with a small label near the pointer.
 * On release the file is drawn flying into the device's glass, and the transfer starts.
 */
import { createContext, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { reducedMotion, springEl } from "../motion/spring";
import { useHubContext } from "../state/hub";
import type { DeskData } from "../tabletop/useDesk";
import { useToast } from "../ui/Toasts";
import { fileKind } from "../views/common";
import { useSend } from "./send";

export interface DropState {
  active: boolean;
  /** The device under the pointer (a device id), or null. */
  over: string | null;
  x: number;
  y: number;
}

const IDLE: DropState = { active: false, over: null, x: 0, y: 0 };
const Ctx = createContext<DropState>(IDLE);

export function useDrop(): DropState {
  return useContext(Ctx);
}

/** The device whose object or drop tray is under a point. Desk objects take their placard and a margin. */
export function hitTest(x: number, y: number): string | null {
  let best: string | null = null;
  for (const el of document.querySelectorAll<HTMLElement>("#view .pagehost [data-drop]")) {
    const r = el.getBoundingClientRect();
    const desk = el.dataset.dropPad === "desk";
    const pad = desk ? 24 : 0;
    const below = desk ? 90 : 0;
    if (x > r.left - pad && x < r.right + pad && y > r.top - pad && y < r.bottom + below) best = el.dataset.drop ?? null;
  }
  return best;
}

export function DropProvider({ desk, children }: { desk: DeskData; children: ReactNode }) {
  const { shell } = useHubContext();
  const toast = useToast();
  const { send } = useSend();
  const [state, setState] = useState<DropState>(IDLE);
  const latest = useRef({ desk, send, toast });
  useEffect(() => {
    latest.current = { desk, send, toast };
  });

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void shell
      .onFileDrop((d) => {
        if (d.type === "leave") {
          setState(IDLE);
          document.body.classList.remove("dragging");
          return;
        }
        const over = hitTest(d.x, d.y);
        if (d.type !== "drop") {
          document.body.classList.add("dragging");
          setState({ active: true, over, x: d.x, y: d.y });
          return;
        }
        document.body.classList.remove("dragging");
        setState(IDLE);
        const { desk: dk, send: sendTo, toast: say } = latest.current;
        const target = over ? dk.byId[over] : undefined;
        if (!target || target.self) return;
        const verdict = dk.drop(target.id);
        if (!verdict.ok) {
          say({ icon: target.state === "offline" ? "moon" : "warn", title: target.state === "offline" ? `${target.name} is asleep` : `Not sent to ${target.name}`, text: target.state === "offline" ? "Sending needs it awake. The file stayed here." : verdict.message, wrap: true });
          return;
        }
        flyIn(d.paths[0] ?? "file", d.x, d.y, target.id);
        void sendTo(target.id, target.name, d.paths);
      })
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [shell]);

  const target = state.over ? desk.byId[state.over] : undefined;
  const label = !state.active ? null : !target || target.self ? null : desk.drop(target.id).ok ? `Send to ${target.name}` : target.state === "offline" ? `${target.name} is asleep` : `Can’t send to ${target.name}`;
  return (
    <Ctx.Provider value={state}>
      {children}
      {label
        ? createPortal(
            <div className="droptag" style={{ transform: `translate3d(${state.x + 18}px, ${state.y + 22}px, 0)` }} aria-hidden="true">
              {label}
            </div>,
            document.body,
          )
        : null}
    </Ctx.Provider>
  );
}

/** The dropped file flies into the target's glass, shrinking to 25% and fading (smooth). */
function flyIn(path: string, x: number, y: number, id: string) {
  if (reducedMotion()) return;
  const glass = document.querySelector<HTMLElement>(`#view .pagehost [data-slot="${id}"] .dv-screen`) ?? document.querySelector<HTMLElement>("#view .pagehost .stage-obj .dv-screen");
  if (!glass) return;
  const name = path.split(/[\\/]/).pop() ?? "file";
  const el = document.createElement("div");
  el.className = "carry";
  el.setAttribute("aria-hidden", "true");
  el.innerHTML = `<span class="ficon ${fileKind(name)}"></span>`;
  document.body.appendChild(el);
  const r = glass.getBoundingClientRect();
  const s = springEl(el, { x: x - 22, y: y - 22, scale: 1, opacity: 1 }, { preset: "smooth" });
  void s.to({ x: r.left + r.width / 2 - 22, y: r.top + r.height / 2 - 22, scale: 0.25, opacity: 0 }).then(() => el.remove());
}
