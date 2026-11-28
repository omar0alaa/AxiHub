/** What a phase 3 review state can drive: the mock hub, the live store, the browser shell, navigation. */
import type { BrowserShell } from "../../api/shell";
import type { MockHub } from "../../api/mock/MockHub";
import type { LiveStore } from "../../live/liveStore";
import type { Route } from "../route";

export interface ReviewContext {
  api: MockHub;
  live: LiveStore;
  shell: BrowserShell | null;
  /** Navigates the main window (after start-up). */
  go: (r: Route) => void;
  after: (ms: number, fn: () => void) => void;
  phone: string;
  tablet: string;
  laptop: string;
}
