/**
 * A pop-out window's page (popout.html, opened by src-tauri/src/popout.rs): one device's live screen in its
 * own window. It joins the device's running stream (the main window stopped decoding it before this window
 * opened), so the stream is decoded once. Close stops the session; Back into AxiHub hands it back to the
 * main window, which opens the device's page and joins the stream again.
 */
import "../styles/fonts.css";
import "../styles/tokens.css";
import "../styles/desk.css";
import "../styles/app.css";

import { emitTo } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { StrictMode, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import { applyPrefs } from "../app/prefs";
import { LiveStore, type DeviceInfo } from "../live/liveStore";
import { mockSource, realSource } from "../live/players";
import { reducedMotion, springEl } from "../motion/spring";
import { PopoutWindow } from "../views/popout/PopoutWindow";

const q = new URLSearchParams(window.location.search);
const id = q.get("device") ?? "";
const kindParam = q.get("kind");
const info: DeviceInfo = {
  name: q.get("name") ?? "Device",
  kind: kindParam === "tablet" || kindParam === "laptop" || kindParam === "desktop" ? kindParam : "phone",
  model: q.get("model"),
};
const mock = (import.meta.env.VITE_HUB_BACKEND as string | undefined)?.trim().toLowerCase() === "mock";
const live = new LiveStore(mock ? mockSource : realSource, null);
const win = getCurrentWindow();

let leaving = false;
/** Stops the session (Close) or keeps the stream for the main window (Back into AxiHub), then closes. */
async function leave(dock: boolean) {
  if (leaving) return;
  leaving = true;
  const root = document.querySelector<HTMLElement>(".popwin");
  if (dock) await emitTo("main", "popout_closed", { device_id: id, dock: true }).catch(() => {});
  live.close(id, dock);
  if (root && !reducedMotion()) await springEl(root, {}, { preset: "snappy" }).to({ opacity: 0 }, { preset: "snappy" });
  await win.destroy().catch(() => win.close());
}

/** The window's own parts around the screen: title bar plus control strip, and the side padding (px). */
const CHROME_H = 92;
const PAD_W = 16;

/**
 * Sizes the window to the device's aspect at `width` (or its current width), kept inside the work area of
 * the screen it is on: a tall device on a short screen gets a narrower window, never one past the taskbar.
 */
async function fitWindow(size: { w: number; h: number }, width: number | null) {
  const { LogicalPosition, LogicalSize } = await import("@tauri-apps/api/dpi");
  const { currentMonitor } = await import("@tauri-apps/api/window");
  const scale = await win.scaleFactor();
  const inner = await win.innerSize();
  const m = await currentMonitor();
  const area = m
    ? { x: m.workArea.position.x / m.scaleFactor, y: m.workArea.position.y / m.scaleFactor, w: m.workArea.size.width / m.scaleFactor, h: m.workArea.size.height / m.scaleFactor }
    : { x: 0, y: 0, w: 1600, h: 1000 };
  const aspect = size.h / size.w;
  let w = Math.min(width ?? inner.width / scale, area.w - 24);
  let h = CHROME_H + (w - PAD_W) * aspect;
  if (h > area.h - 24) {
    h = area.h - 24;
    w = PAD_W + (h - CHROME_H) / aspect;
  }
  await win.setSize(new LogicalSize(Math.round(w), Math.round(h)));
  // Keep it on the screen: move it up or left when the new size runs past the work area's edge.
  const pos = await win.outerPosition();
  const x = pos.x / scale;
  const y = pos.y / scale;
  const nx = Math.max(area.x + 8, Math.min(x, area.x + area.w - w - 8));
  const ny = Math.max(area.y + 8, Math.min(y, area.y + area.h - h - 8));
  if (Math.abs(nx - x) > 1 || Math.abs(ny - y) > 1) await win.setPosition(new LogicalPosition(Math.round(nx), Math.round(ny)));
}

function Popout() {
  const view = useSyncExternalStore(live.subscribe, () => live.getState()[id] ?? live.view(id));
  const [pinned, setPinned] = useState(false);
  const sized = useRef<string | null>(null);
  const rootRef = useRef<HTMLElement>(null);

  useEffect(() => {
    document.title = `${info.name} · AxiHub`;
    live.open(id, info);
    // The window opens 16 px below its place and settles (smooth): drawn inside the window, which cannot
    // itself be animated smoothly by the system.
    const r = rootRef.current;
    if (r && !reducedMotion()) {
      const s = springEl(r, { y: 16, opacity: 0 }, { preset: "smooth" });
      s.jump({ y: 16, opacity: 0 });
      void s.to({ y: 0, opacity: 1 }).then(() => {
        if (s.settled()) r.style.transform = "";
      });
    }
    let off: (() => void) | undefined;
    void win
      .onCloseRequested((e) => {
        e.preventDefault();
        void leave(false);
      })
      .then((u) => (off = u));
    return () => off?.();
  }, []);

  // Once the picture's size is known (and when the device turns), the window takes the device's aspect: the
  // screen fills the body, and the window stays inside the screen it is on.
  const shape = view.size ? `${view.size.w}x${view.size.h}` : null;
  useEffect(() => {
    if (!view.size || sized.current === shape) return;
    sized.current = shape;
    const size = view.size;
    void fitWindow(size, sizeFor(size)).catch(() => {});
    // The first fit keeps the window's width; a turn keeps its area roughly, so a phone turned sideways does
    // not become a strip.
    function sizeFor(s: { w: number; h: number }) {
      return s.w > s.h ? Math.min(900, Math.max(520, s.w / 2)) : null;
    }
  }, [shape, view.size]);

  // Resized by its edges: snap the height back to the device's aspect when the resizing stops.
  useEffect(() => {
    let t = 0;
    const on = () => {
      window.clearTimeout(t);
      t = window.setTimeout(async () => {
        if (!view.size) return;
        const scale = await win.scaleFactor();
        const inner = await win.innerSize();
        const want = Math.round(CHROME_H + ((inner.width / scale - PAD_W) * view.size.h) / view.size.w);
        if (Math.abs(want - inner.height / scale) > 3) await fitWindow(view.size, null).catch(() => {});
      }, 220);
    };
    window.addEventListener("resize", on);
    return () => {
      window.removeEventListener("resize", on);
      window.clearTimeout(t);
    };
  }, [view.size]);

  return (
    <PopoutWindow
      id={id}
      name={info.name}
      live={live}
      view={view}
      native
      pinned={pinned}
      winRef={rootRef}
      onPin={(on) => {
        setPinned(on);
        void win.setAlwaysOnTop(on).catch(() => {});
      }}
      onDock={() => void leave(true)}
      onClose={() => void leave(false)}
    />
  );
}

applyPrefs();
const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <Popout />
    </StrictMode>,
  );
