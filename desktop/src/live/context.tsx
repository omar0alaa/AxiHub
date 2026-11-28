import { createContext, useContext, useSyncExternalStore, type ReactNode } from "react";
import type { LiveStore, LiveView } from "./liveStore";
import type { InPagePopouts, InPageWindow } from "./popouts";

interface LiveCtx {
  live: LiveStore;
  /** Set in a browser preview, where pop-outs are drawn over the page. */
  inPage: InPagePopouts | null;
}

const Ctx = createContext<LiveCtx | null>(null);

export function LiveProvider({ live, inPage, children }: { live: LiveStore; inPage: InPagePopouts | null; children: ReactNode }) {
  return <Ctx.Provider value={{ live, inPage }}>{children}</Ctx.Provider>;
}

export function useLiveStore(): LiveStore {
  const c = useContext(Ctx);
  if (!c) throw new Error("useLiveStore must be used inside <LiveProvider>");
  return c.live;
}

/** Every device's live view; re-renders when any changes. */
export function useLiveViews(): Record<string, LiveView> {
  const live = useLiveStore();
  return useSyncExternalStore(live.subscribe, live.getState);
}

export function useLive(id: string): LiveView {
  const live = useLiveStore();
  const views = useSyncExternalStore(live.subscribe, live.getState);
  return views[id] ?? live.view(id);
}

const NONE: InPageWindow[] = [];
const noop = () => () => {};

export function useInPagePopouts(): { host: InPagePopouts | null; windows: InPageWindow[] } {
  const c = useContext(Ctx);
  const host = c?.inPage ?? null;
  const windows = useSyncExternalStore(host ? host.subscribe : noop, host ? host.getState : () => NONE);
  return { host, windows };
}
