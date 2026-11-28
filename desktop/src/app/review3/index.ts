/**
 * Phase 3 review states (?p3=<state>, the prototype's own names: spec/phase3.md 0), with the mock backend.
 * Each area handles its own states (messages.ts, media.ts); this runs them once the main window can navigate.
 * Calls, files and the smaller additions have no review states yet: they are reached with the mock menu.
 * They do nothing with the real backend.
 */
import { fakeDeviceId } from "../../api/mock/ids";
import type { MockHub } from "../../api/mock/MockHub";
import type { BrowserShell } from "../../api/shell";
import type { LiveStore } from "../../live/liveStore";
import type { Route } from "../route";
import type { ReviewContext } from "./context";
import { review as media } from "./media";
import { review as messages } from "./messages";

let navigate: ((r: Route) => void) | null = null;
const waiting: (() => void)[] = [];

/** The main window registers its navigation once it is up. */
export function registerReviewNavigator(go: (r: Route) => void): void {
  navigate = go;
  for (const fn of waiting.splice(0)) fn();
}

export function runPhase3Review(state: string, api: MockHub, live: LiveStore, shell: BrowserShell | null): void {
  const ctx: ReviewContext = {
    api,
    live,
    shell,
    go: (r) => (navigate ? navigate(r) : waiting.push(() => navigate?.(r))),
    after: (ms, fn) => void window.setTimeout(fn, ms),
    phone: fakeDeviceId("phone"),
    tablet: fakeDeviceId("tablet"),
    laptop: fakeDeviceId("laptop"),
  };
  for (const area of [messages, media]) if (area(state, ctx)) return;
  console.warn(`AxiHub review: no phase 3 state called "${state}"`);
}
