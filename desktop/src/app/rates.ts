/**
 * How fast each running transfer moves, from its progress events (at most four a second), for "6.2 MB/s" and
 * "5 s left". Kept outside React; fed by the store's transfer events.
 */
import { useEffect, useSyncExternalStore } from "react";
import { transferRate } from "../lib/transfers";
import type { HubStore } from "../state/store";

let rates: Record<string, number> = {};
const readings = new Map<string, { at: number; bytes: number }>();
const listeners = new Set<() => void>();

function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => listeners.delete(fn);
}

export function useRates(): Record<string, number> {
  return useSyncExternalStore(subscribe, () => rates);
}

/** Follows the store's transfer events for as long as the main window runs. */
export function useRateTracker(store: HubStore) {
  useEffect(
    () =>
      store.onTransfer(({ transfer: t }) => {
        if (t.state !== "transferring") {
          readings.delete(t.id);
          return;
        }
        const now = { at: Date.now(), bytes: t.bytes_done };
        const prev = readings.get(t.id);
        const r = transferRate(prev, now);
        if (!prev || r !== null) readings.set(t.id, now);
        if (r !== null) {
          // Smooth it a little, so the number does not jump with every event.
          const old = rates[t.id];
          rates = { ...rates, [t.id]: old ? old * 0.6 + r * 0.4 : r };
          for (const l of [...listeners]) l();
        }
      }),
    [store],
  );
}
