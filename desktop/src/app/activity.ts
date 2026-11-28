/**
 * What this window adds to the core's activity record (contract 10 "Activity"): the core records what happens
 * between devices itself (pairing, connections, clipboard, files, links, rings, texts, calls, the screen seen
 * without debugging), so only what it cannot see is recorded here: a screen shown with full control (the adb
 * engine runs in the shell, not in the core), as `screen_viewed` with its seconds and `route: full`.
 */
import { useEffect } from "react";
import type { LiveStore, LiveView } from "../live/liveStore";
import type { HubStore } from "../state/store";

/** Records full-control screen sessions as they end, for as long as the main window runs. */
export function useActivityRecorder(store: HubStore, live: LiveStore) {
  useEffect(() => {
    const started = new Map<string, number>();
    let prev: Record<string, LiveView> = live.getState();
    const off = live.subscribe(() => {
      const views = live.getState();
      for (const [id, v] of Object.entries(views)) {
        if (v.route !== "full") continue;
        if (v.phase === "on" && prev[id]?.phase !== "on" && !started.has(id)) started.set(id, Date.now());
        if ((v.phase === "off" || v.phase === "failed" || v.popped) && started.has(id)) {
          const seconds = Math.round((Date.now() - started.get(id)!) / 1000);
          started.delete(id);
          // A debug build's screen test (adb:<serial>) is not a paired device: the core would refuse its id.
          if (id.startsWith("adb:")) continue;
          void store.api.add_activity("screen_viewed", id, { seconds: String(seconds), route: "full" }).catch(() => {});
        }
      }
      prev = views;
    });
    return off;
  }, [store, live]);
}
