/**
 * Development-only review hooks, read from the URL of the Vite dev server:
 *
 *   ?view=add|settings|logs|self|dev|device:<n>    open that page first (<n> = 1-based paired device)
 *   ?tab=overview|screen|notifications|files|details   with view=device:<n>, open that view of the device
 *   ?screen=first-use|fetching|failed-download|ready|session|phone-off|phone-pairing|tablet-prompt|tablet-unknown|conflict|closed
 *                                                   the mock's Android screen state at start
 *   ?theme=light|dark                               force a theme (sets <html data-theme>)
 *   ?simulate=incoming|pair|pair-wait               drive the mock into a pairing state after start-up
 *   ?simulate=ring|offer|link|transfer|offline      phase 2: this computer rung, files waiting for an answer,
 *                                                   a link arriving, a transfer running, the phone offline
 *   ?mock=empty|slow|fail|phase1                    no devices; a start-up that never finishes; a start-up error;
 *                                                   a hub without phase 2 (what the real core shows today)
 *
 * They exist so screenshots of every state can be taken without clicking. They
 * do nothing in production builds (import.meta.env.DEV is false there).
 */
import type { HubApi } from "../api/contract";
import { fakeDeviceId } from "../api/mock/ids";
import { isMockHub, MOCK_TIMING, type MockHubOptions } from "../api/mock/MockHub";
import type { MockScreenScenario } from "../api/mock/MockScreen";
import { DEVICE_TAB_IDS, type DeviceTabId } from "../lib/features";
import { SELF_TAB, type Route } from "./route";

function params(): URLSearchParams | null {
  if (!import.meta.env.DEV || typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search);
}

export function reviewRoute(pairedIds: readonly string[]): Route | null {
  const view = params()?.get("view");
  if (!view) return null;
  if (view === "add" || view === "settings" || view === "logs" || view === "dev") return { view };
  if (view === "self") return { view: "device", id: SELF_TAB };
  const m = /^device:(\d+)$/.exec(view);
  const id = m ? pairedIds[Number(m[1]) - 1] : undefined;
  return id ? { view: "device", id } : null;
}

/** The device view to open first, from ?tab=. */
export function reviewDeviceTab(route: Route): Record<string, DeviceTabId> {
  const tab = params()?.get("tab");
  if (route.view !== "device" || !tab || !(DEVICE_TAB_IDS as readonly string[]).includes(tab)) return {};
  return { [route.id]: tab as DeviceTabId };
}

export function reviewMockOptions(): MockHubOptions {
  const mock = params()?.get("mock");
  if (mock === "empty") return { scenario: "empty" };
  if (mock === "slow") return { startDelayMs: 60_000 };
  if (mock === "fail") return { failStart: true };
  if (mock === "phase1") return { phase2: false };
  return {};
}

const SCREEN_SCENARIOS: readonly MockScreenScenario[] = [
  "first-use",
  "fetching",
  "failed-download",
  "ready",
  "session",
  "phone-off",
  "phone-pairing",
  "tablet-prompt",
  "tablet-unknown",
  "conflict",
  "closed",
];

/** The mock's Screen state at start, from ?screen=. */
export function reviewScreenScenario(): MockScreenScenario | undefined {
  const s = params()?.get("screen");
  return SCREEN_SCENARIOS.find((x) => x === s);
}

export function applyReviewTheme(): void {
  const theme = params()?.get("theme");
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
}

export function runReviewScenario(api: HubApi): void {
  const scenario = params()?.get("simulate");
  if (!scenario || !isMockHub(api)) return;
  const den = fakeDeviceId("den");
  const phone = fakeDeviceId("phone");
  const after = MOCK_TIMING.discoveryMs[0] + 300;
  const p2 = api.phase2;
  if (scenario === "incoming") {
    setTimeout(() => {
      void api.set_pairing_open(true).then(() => api.simulateIncomingRequest("code"));
    }, 600);
  } else if (scenario === "pair" || scenario === "pair-wait") {
    setTimeout(() => {
      void api.pair_with_nearby(den).then((s) => {
        if (scenario === "pair-wait") {
          setTimeout(() => void api.confirm_pairing(s.session_id, true), MOCK_TIMING.connectMs + 100);
          api.setNextOutcome(null);
        }
      });
    }, after);
    if (scenario === "pair-wait") api.setNextOutcome("no_answer");
  } else if (scenario === "ring") {
    setTimeout(() => p2?.simulateRingRequest(phone), 500);
  } else if (scenario === "offer") {
    setTimeout(() => p2?.simulateIncomingTransfer(phone, { ask: true }), 500);
  } else if (scenario === "link") {
    setTimeout(() => p2?.simulateIncomingLink(phone), 500);
  } else if (scenario === "transfer") {
    setTimeout(() => void api.send_files(phone, ["C:\\Users\\you\\Videos\\Holiday in Porto.mp4"]), 300);
  } else if (scenario === "offline") {
    setTimeout(() => api.toggleOnline(phone), 300);
  }
}
