/**
 * Picks the backend at start-up.
 *
 * The real backend (the core, through Tauri commands) is the default. The build flag
 * VITE_HUB_BACKEND=mock selects the in-memory mock instead, for developing the UI.
 *
 * With the real backend:
 * - inside the AxiHub shell, the shell is asked through `backend_available` whether the core
 *   is part of the build. It always is; an explicit "no" (a shell built without the core)
 *   falls back to the mock, marked as such;
 * - in a plain browser (`pnpm dev`) there is no core to reach, so the mock runs and its strip
 *   says why. This is the only way the mock appears without being asked for.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import type { HubApi } from "./contract";
import { MockHub, type MockHubOptions } from "./mock/MockHub";
import { TauriHub } from "./tauri/TauriHub";

export type BackendFlag = "mock" | "tauri";

export interface BackendChoice {
  api: HubApi;
  /** Set when the real backend was wanted but the mock is running instead. */
  fallbackReason: string | null;
}

export function backendFlag(): BackendFlag {
  const raw = (import.meta.env.VITE_HUB_BACKEND as string | undefined)?.trim().toLowerCase();
  return raw === "mock" ? "mock" : "tauri";
}

export function inTauriShell(): boolean {
  try {
    return isTauri();
  } catch {
    return false;
  }
}

export async function chooseBackend(flag: BackendFlag = backendFlag(), mockOptions: MockHubOptions = {}): Promise<BackendChoice> {
  const mock = (fallbackReason: string | null): BackendChoice => ({ api: new MockHub(mockOptions), fallbackReason });
  if (flag === "mock") return mock(null);

  if (!inTauriShell()) return mock("Running outside the AxiHub app, so the core cannot be reached.");
  try {
    const available = await invoke<boolean>("backend_available");
    if (!available) return mock("This build of the app has no core in it.");
  } catch {
    // The shell did not answer; the real backend reports what is wrong on the start-up screen.
  }
  return { api: new TauriHub(), fallbackReason: null };
}
