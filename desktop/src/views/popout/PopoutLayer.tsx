/**
 * Pop-outs drawn over the page, for a browser preview of the app (the real app opens separate windows).
 * Each holds its device's session (the same canvas the page had). The first opens at the right edge; each
 * new one to the left of the last, vertically centred on it. They open 16 px below their place and settle
 * (smooth), drag by the title bar (the drag spring), come forward when clicked, and fade when closed (snappy).
 */
import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent as RPointerEvent } from "react";
import { useInPagePopouts, useLiveStore, useLiveViews } from "../../live/context";
import type { InPagePopouts, InPageWindow } from "../../live/popouts";
import { reducedMotion, springEl, type ElementSprings } from "../../motion/spring";
import { PopoutWindow } from "./PopoutWindow";

const placed = new Map<string, { x: number; y: number }>();

export function PopoutLayer() {
  const { host, windows } = useInPagePopouts();
  if (!host) return null;
  return (
    <>
      {windows.map((w) => (
        <InPageWin key={w.id} w={w} host={host} all={windows} />
      ))}
    </>
  );
}

function InPageWin({ w, host, all }: { w: InPageWindow; host: InPagePopouts; all: InPageWindow[] }) {
  const live = useLiveStore();
  const views = useLiveViews();
  const el = useRef<HTMLElement>(null);
  const sp = useRef<ElementSprings | null>(null);
  const pos = useRef<{ x: number; y: number } | null>(placed.get(w.id) ?? null);
  const [, force] = useState(0);
  const view = views[w.id] ?? live.view(w.id);
  const tablet = w.info.kind === "tablet";
  const sw = tablet ? Math.min(600, window.innerWidth * 0.46) : Math.min(270, window.innerWidth * 0.36);
  const aspect = view.size ? view.size.h / view.size.w : tablet ? 1288 / 1920 : 2400 / 1080;
  const sh = sw * aspect;

  useLayoutEffect(() => {
    const e = el.current;
    if (!e) return;
    if (!pos.current) {
      const ww = e.offsetWidth;
      const wh = e.offsetHeight;
      let x = window.innerWidth - ww - 28;
      let y = Math.max(70, (window.innerHeight - wh) / 2);
      const others = all.filter((o) => o.id !== w.id && placed.has(o.id));
      const last = others[others.length - 1];
      if (last) {
        const p = placed.get(last.id)!;
        const lastEl = document.querySelector<HTMLElement>(`[data-pop="${CSS.escape(last.id)}"]`);
        const lh = lastEl?.offsetHeight ?? wh;
        x = Math.max(16, p.x - ww - 20);
        y = Math.max(70, p.y + (lh - wh) / 2);
      }
      pos.current = { x, y };
      placed.set(w.id, pos.current);
    }
    const s = springEl(e, { x: pos.current.x, y: pos.current.y + 16, opacity: 0, scale: 0.96 }, { preset: "smooth" });
    sp.current = s;
    s.jump({ x: pos.current.x, y: pos.current.y + 16, opacity: 0, scale: 0.96 });
    void s.to({ y: pos.current.y, opacity: 1, scale: 1 });
    force((n) => n + 1);
    // Placed once, when it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Bring forward: a little hop so it is found.
  const nudge = useRef(w.nudge);
  useEffect(() => {
    if (w.nudge === nudge.current) return;
    nudge.current = w.nudge;
    if (!reducedMotion()) sp.current?.kick({ y: -260 });
  }, [w.nudge]);

  const drag = (e: RPointerEvent) => {
    if ((e.target as HTMLElement).closest("button") || !pos.current) return;
    const bar = e.currentTarget as HTMLElement;
    const ox = e.clientX - pos.current.x;
    const oy = e.clientY - pos.current.y;
    bar.setPointerCapture(e.pointerId);
    const mv = (ev: PointerEvent) => {
      pos.current = { x: ev.clientX - ox, y: Math.max(0, ev.clientY - oy) };
      placed.set(w.id, pos.current);
      void sp.current?.to({ x: pos.current.x, y: pos.current.y }, { preset: "drag" });
    };
    const up = () => {
      bar.removeEventListener("pointermove", mv);
      bar.removeEventListener("pointerup", up);
    };
    bar.addEventListener("pointermove", mv);
    bar.addEventListener("pointerup", up);
  };

  const leave = (dock: boolean) => {
    const e = el.current;
    const finish = () => {
      placed.delete(w.id);
      // The live store hears this: Close stops the session; Back into AxiHub opens the device's page.
      host.finish(w.id, dock);
    };
    if (!e || reducedMotion()) return finish();
    void springEl(e, {}, { preset: "snappy" })
      .to({ opacity: 0, scale: 0.96 }, { preset: "snappy" })
      .then(finish);
  };

  return (
    <div data-pop={w.id} style={{ position: "fixed", left: 0, top: 0, zIndex: w.z }}>
      <PopoutWindow
        id={w.id}
        name={w.info.name}
        live={live}
        view={view}
        native={false}
        pinned={w.pinned}
        winRef={el}
        style={{ position: "relative" }}
        screenStyle={{ width: sw, height: sh, flex: "none" }}
        onPointerDown={() => host.raise(w.id)}
        onDragStart={drag}
        onPin={(on) => host.pin(w.id, on)}
        onDock={() => leave(true)}
        onClose={() => leave(false)}
      />
    </div>
  );
}
