/**
 * Review hooks for the mock backend, read from the URL of the dev server (and the mock build), so every state
 * of every screen can be opened and captured without clicking. They mirror the Tabletop prototype's URL
 * parameters. They do nothing with the real backend.
 *
 *   ?view=home|device|history|pair|settings|log|transfers|thisdevice|appmodes|firstrun|errors|hubfail|dev
 *   &device=phone|tablet|laptop|pc            which device a device view shows (default phone)
 *   &live=starting|lost|failed|popped|off|mouse|asleep|focus|wireless|cable|allow|tools|adb
 *   &state=ringing|reply|notify|offline|empty|two-popped
 *   &count=1|2|4|5|9                           how many devices are on the desk
 *   &step=nearby|code|done|nothing (pair) · search (history) · progress|done (send)
 *   &prompt=files|saved|link|ring|pairreq|failed|getapp
 *   &sec=<settings section>  &theme=light|dark  &motion=reduced
 *   &mock=empty|slow|fail|phase1               start-up variants
 *   &paper=overview|messages|calls|files       which paper of a device page lies open (phase 3)
 *   &p3=<state>                                a phase 3 state, as the prototype's ?p3= (see runPhase3Review)
 */
import type { HubApi } from "../api/contract";
import { fakeDeviceId } from "../api/mock/ids";
import { isMockHub, type MockHubOptions } from "../api/mock/MockHub";
import type { MockScreen, MockScreenScenario } from "../api/mock/MockScreen";
import type { LiveStore } from "../live/liveStore";
import { mockSource } from "../live/players";
import type { InPagePopouts } from "../live/popouts";
import { runPhase3Review } from "./review3";
import type { BrowserShell } from "../api/shell";
import type { Route } from "./route";

function params(): URLSearchParams | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search);
}

export function reviewParam(name: string): string | null {
  return params()?.get(name) ?? null;
}

const DEVICE: Record<string, string> = { phone: "phone", tablet: "tablet", laptop: "laptop" };

export function reviewDeviceId(): string {
  const d = reviewParam("device") ?? "phone";
  if (d === "pc") return "self";
  return fakeDeviceId(DEVICE[d] ?? "phone");
}

export function reviewMockOptions(): MockHubOptions {
  const mock = reviewParam("mock");
  if (mock === "empty") return { scenario: "empty" };
  if (mock === "slow") return { startDelayMs: 60_000 };
  if (mock === "fail") return { failStart: true };
  if (mock === "phase1") return { phase2: false };
  const view = reviewParam("view");
  const count = Number(reviewParam("count") ?? "0");
  if (view === "firstrun" || count === 1) return { scenario: "empty" };
  if (count === 2) return { scenario: "phone" };
  if (count === 5) return { scenario: "desk", extraDevices: 1 };
  if (count === 9) return { scenario: "desk", extraDevices: 5 };
  if (reviewParam("state") === "default") return {};
  return { scenario: "desk" };
}

export function reviewScreenScenario(): MockScreenScenario {
  const s = reviewParam("screen");
  const live = reviewParam("live");
  // Phase 3: the states where the phone's screen is offered without debugging need full control missing.
  if (["overview", "overview-cards", "overview-clip", "routes", "consent", "basic", "viewonly", "declined", "noanswer", "busy", "setup"].includes(reviewParam("p3") ?? "")) return "phone-off";
  if (live === "tools") return "first-use";
  if (live === "adb") return "conflict";
  if (live === "wireless") return "phone-off";
  if (live === "allow") return "tablet-prompt";
  const known: MockScreenScenario[] = ["first-use", "fetching", "failed-download", "ready", "session", "phone-off", "phone-pairing", "tablet-prompt", "tablet-unknown", "conflict", "closed"];
  return known.find((k) => k === s) ?? "ready";
}

export function reviewRoute(): Route | null {
  const view = reviewParam("view");
  if (!view) return null;
  const id = reviewDeviceId();
  switch (view) {
    case "home":
    case "firstrun":
      return { view: "home" };
    case "device": {
      const paper = reviewParam("paper");
      return { view: "device", id, reply: reviewParam("state") === "reply" ? "first" : undefined, paper: paper === "messages" || paper === "calls" || paper === "files" || paper === "overview" ? paper : undefined };
    }
    case "thisdevice":
      return { view: "device", id: "self" };
    case "history":
      return { view: "history", id };
    case "pair":
      return { view: "pair" };
    case "settings":
      return { view: "settings", sec: reviewParam("sec") ?? undefined };
    case "log":
      return { view: "log" };
    case "transfers":
      return { view: "transfers" };
    case "appmodes":
      return { view: "appmodes", id, from: "device" };
    case "errors":
      return { view: "errors" };
    case "dev":
      return { view: "dev" };
    default:
      return null;
  }
}

export function applyReviewTheme(): void {
  const theme = reviewParam("theme");
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
  if (reviewParam("motion") === "reduced") document.documentElement.dataset.motion = "reduced";
}

/** After start-up: put the mock into the state the URL asks for. */
export function runReview(api: HubApi, screen: MockScreen | null, live: LiveStore, inPage: InPagePopouts | null, shell: BrowserShell | null = null): void {
  if (!isMockHub(api)) return;
  const p3 = reviewParam("p3");
  if (p3) runPhase3Review(p3, api, live, shell);
  const p2 = api.phase2;
  const phone = fakeDeviceId("phone");
  const tablet = fakeDeviceId("tablet");
  const id = reviewDeviceId();
  const liveParam = reviewParam("live");
  const state = reviewParam("state");
  const prompt = reviewParam("prompt");
  const step = reviewParam("step");
  const after = (ms: number, fn: () => void) => window.setTimeout(fn, ms);

  if (liveParam === "cable") screen?.setTabletLink("unplugged");
  else if (liveParam === "allow") screen?.setTabletLink("prompt");
  else if (reviewParam("device") === "tablet") screen?.setTabletLink("connected");
  if (liveParam === "lost" || liveParam === "failed") after(1600, () => mockSource.players.get(`mock-${id}`)?.simulateDrop());
  if (liveParam === "failed") {
    // Every retry fails, so the page reaches "Couldn't get the screen back" quickly.
    after(1700, () => {
      mockSource.failNext = "device_not_answering";
      live.retry(id);
    });
    after(1900, () => {
      mockSource.failNext = "device_not_answering";
      live.retry(id);
    });
    after(2100, () => {
      mockSource.failNext = "device_not_answering";
      live.retry(id);
    });
  }
  if (liveParam === "asleep") after(1600, () => mockSource.players.get(`mock-${id}`)?.simulateSleep(true));
  if (liveParam === "mouse") after(300, () => live.setMode(id, "mouse"));
  // Stopped by the user: the remote's Stop, so the page keeps it stopped (closing the session alone would
  // let the page start it again).
  if (liveParam === "off") after(2200, () => [...document.querySelectorAll<HTMLButtonElement>(".controls button")].find((x) => x.textContent?.trim() === "Stop")?.click());
  if (liveParam === "popped") after(1500, () => void live.popOut(id, { name: id === tablet ? "MatePad tablet" : "Pixel phone", kind: id === tablet ? "tablet" : "phone" }));
  if (state === "two-popped") {
    screen?.setTabletLink("connected");
    after(400, () => void live.popOut(phone, { name: "Pixel phone", kind: "phone" }));
    after(700, () => void live.popOut(tablet, { name: "MatePad tablet", kind: "tablet" }));
  }
  if (liveParam === "focus") after(1500, () => document.querySelector<HTMLCanvasElement>(".stage-obj canvas")?.focus());
  if (state === "ringing") after(300, () => void api.ring(id));
  if (state === "offline") after(100, () => api.toggleOnline(id));
  if (state === "notify") after(1200, () => p2?.simulateNotificationKind(phone, "message"));
  if (prompt === "files") after(500, () => p2?.simulateIncomingTransfer(phone, { ask: true, names: ["IMG_2041.jpg", "IMG_2042.jpg"] }));
  if (prompt === "saved") after(500, () => p2?.simulateIncomingTransfer(phone, { names: ["IMG_2041.jpg", "IMG_2042.jpg"] }));
  if (prompt === "link") after(500, () => p2?.simulateIncomingLink(phone));
  if (prompt === "ring") after(500, () => p2?.simulateRingRequest(phone));
  if (prompt === "pairreq") after(500, () => void api.set_pairing_open(true).then(() => api.simulateIncomingRequest("code")));
  if (prompt === "failed") after(300, () => void api.send_files(tablet, ["C:\\Users\\you\\Videos\\Rules fail.mp4"]));
  if (step === "progress" || step === "done") after(300, () => void api.send_files(phone, [step === "done" ? "C:\\Users\\you\\Pictures\\Dunes.jpg" : "C:\\Users\\you\\Videos\\Holiday in Porto.mp4"]));
  if (step === "code") after(2200, () => void api.pair_with_nearby(fakeDeviceId("den")));
  void inPage;
}
