import { createContext, useContext, useSyncExternalStore, type ReactNode } from "react";
import type { HubApi } from "../api/contract";
import type { ScreenApi } from "../api/screen";
import type { ShellApi } from "../api/shell";
import type { ScreenState, ScreenStore } from "./screenStore";
import type { HubState, HubStore } from "./store";

export interface HubContextValue {
  store: HubStore;
  api: HubApi;
  /** Set when the real backend was requested but the mock is running instead. */
  fallbackReason: string | null;
  /** The desktop shell's own services (pickers, drops, links), whichever backend runs. */
  shell: ShellApi;
  /** Android screens and the clipboard worker (the shell's, or the mock's with the mock hub). */
  screen: ScreenApi;
  screenStore: ScreenStore;
}

const HubContext = createContext<HubContextValue | null>(null);

export function HubProvider({ value, children }: { value: HubContextValue; children: ReactNode }) {
  return <HubContext.Provider value={value}>{children}</HubContext.Provider>;
}

export function useHubContext(): HubContextValue {
  const ctx = useContext(HubContext);
  if (!ctx) throw new Error("useHubContext must be used inside <HubProvider>");
  return ctx;
}

/** Reads a slice of hub state and re-renders when it changes. Selectors must return stable values. */
export function useHub<T>(selector: (state: HubState) => T): T {
  const { store } = useHubContext();
  return useSyncExternalStore(store.subscribe, () => selector(store.getState()));
}

export function useApi(): HubApi {
  return useHubContext().api;
}

export function useShell(): ShellApi {
  return useHubContext().shell;
}

/** Reads a slice of the Screen feature's state. Selectors must return stable values. */
export function useScreen<T>(selector: (state: ScreenState) => T): T {
  const { screenStore } = useHubContext();
  return useSyncExternalStore(screenStore.subscribe, () => selector(screenStore.getState()));
}
