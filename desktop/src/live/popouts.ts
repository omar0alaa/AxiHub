/**
 * Where pop-out windows live.
 *
 * - In the app: a separate window per device (src-tauri/src/popout.rs), each running the same player in its
 *   own web view (popout.html) and joining the device's stream.
 * - In a browser preview (pnpm dev:mock): windows drawn over the page, holding the session's own canvas.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { DeviceInfo, PopoutHost } from "./liveStore";

export const nativePopouts: PopoutHost = {
  native: true,
  async open(id, info) {
    await invoke("popout_open", { device_id: id, name: info.name, kind: info.kind, model: info.model ?? null });
  },
  async focus(id) {
    await invoke("popout_focus", { device_id: id }).catch(() => {});
  },
  async close(id) {
    await invoke("popout_close", { device_id: id }).catch(() => {});
  },
  list() {
    return invoke<string[]>("popout_list");
  },
  async onClosed(fn) {
    return listen<{ device_id: string; dock: boolean }>("popout_closed", (e) => fn(e.payload.device_id, e.payload.dock));
  },
};

export interface InPageWindow {
  id: string;
  info: DeviceInfo;
  z: number;
  pinned: boolean;
  /** Bumped by "bring forward", so the window can give a little hop. */
  nudge: number;
}

/** Pop-outs drawn over the page (browser preview), with the state their layer renders. */
export class InPagePopouts implements PopoutHost {
  readonly native = false;
  private wins: InPageWindow[] = [];
  private z = 300;
  private readonly listeners = new Set<() => void>();
  private readonly closed = new Set<(id: string, dock: boolean) => void>();

  getState = () => this.wins;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };
  private set(w: InPageWindow[]) {
    this.wins = w;
    for (const l of [...this.listeners]) l();
  }

  async open(id: string, info: DeviceInfo) {
    if (this.wins.some((w) => w.id === id)) return this.focus(id);
    this.set([...this.wins, { id, info, z: ++this.z, pinned: false, nudge: 0 }]);
  }
  async focus(id: string) {
    this.set(this.wins.map((w) => (w.id === id ? { ...w, z: ++this.z, nudge: w.nudge + 1 } : w)));
  }
  raise(id: string) {
    this.set(this.wins.map((w) => (w.id === id ? { ...w, z: ++this.z } : w)));
  }
  pin(id: string, on: boolean) {
    this.set(this.wins.map((w) => (w.id === id ? { ...w, pinned: on, z: ++this.z } : w)));
  }
  async close(id: string) {
    this.finish(id, false);
  }
  /** The window's own buttons: Close (stops) or Back into AxiHub (docks). */
  finish(id: string, dock: boolean) {
    if (!this.wins.some((w) => w.id === id)) return;
    this.set(this.wins.filter((w) => w.id !== id));
    for (const f of [...this.closed]) f(id, dock);
  }
  async list() {
    return this.wins.map((w) => w.id);
  }
  async onClosed(fn: (id: string, dock: boolean) => void) {
    this.closed.add(fn);
    return () => this.closed.delete(fn);
  }
}
