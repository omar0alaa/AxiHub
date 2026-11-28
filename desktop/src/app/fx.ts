/**
 * Short-lived effects the views share: a device's face says "Sent" for 2.6 s after a transfer arrives, and
 * the device gives a small hop. Kept outside React state so any view can trigger and read them.
 */
import { useSyncExternalStore } from "react";

export interface FxState {
  sent: Record<string, { file: string; until: number }>;
  hop: Record<string, number>;
}

let state: FxState = { sent: {}, hop: {} };
const listeners = new Set<() => void>();

function set(next: FxState) {
  state = next;
  for (const l of [...listeners]) l();
}

export const fx = {
  getState: () => state,
  subscribe(fn: () => void) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
  /** The face shows "Sent" with the file's name, and the device hops. */
  sent(id: string, file: string) {
    const until = Date.now() + 2600;
    set({ sent: { ...state.sent, [id]: { file, until } }, hop: { ...state.hop, [id]: (state.hop[id] ?? 0) + 1 } });
    window.setTimeout(() => {
      if (state.sent[id]?.until === until) {
        const { [id]: _gone, ...rest } = state.sent;
        set({ ...state, sent: rest });
      }
    }, 2600);
  },
};

export function useFx(): FxState {
  return useSyncExternalStore(fx.subscribe, fx.getState);
}
