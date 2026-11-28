import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { HubApi, PairedDevice } from "../contract";
import type { ScreenNotice, ScreenSnapshot } from "../screen";
import { fakeDeviceId } from "./ids";
import { MOCK_SCREEN_TIMING, MockScreen } from "./MockScreen";

const PHONE = fakeDeviceId("phone");
const TABLET = fakeDeviceId("tablet");

function paired(id: string, name: string, type: "phone" | "tablet"): PairedDevice {
  return { id, name, device_type: type, platform: "android", paired_at: 1, state: "online", path: "direct", rtt_ms: 9, last_seen: 1, status: null, capabilities: [], disabled_capabilities: [], addresses: [], model: null };
}

/** Just enough of a hub for the mock screen: the paired list. */
function hub(): HubApi {
  const list = [paired(PHONE, "Pixel phone", "phone"), paired(TABLET, "MatePad tablet", "tablet")];
  return { list_paired: async () => list, on: async () => () => {} } as unknown as HubApi;
}

async function settle(): Promise<void> {
  await vi.advanceTimersByTimeAsync(0);
}

describe("MockScreen", () => {
  let latest: ScreenSnapshot | null;
  let notices: ScreenNotice[];

  beforeEach(() => {
    vi.useFakeTimers();
    latest = null;
    notices = [];
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  async function make(scenario?: ConstructorParameters<typeof MockScreen>[1]): Promise<MockScreen> {
    const s = new MockScreen(hub(), scenario);
    await s.onChanged((snap) => (latest = snap));
    await s.onNotice((n) => notices.push(n));
    await settle();
    latest = await s.state();
    return s;
  }

  it("starts without tools, downloads them with progress, then offers the phone's clipboard worker", async () => {
    const s = await make();
    expect(latest?.tools.state).toBe("missing");
    expect(latest?.devices[PHONE]?.readiness.state).toBe("no_tools");
    await s.fetchTools();
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.fetchStepMs * 3);
    expect(latest?.tools).toMatchObject({ state: "fetching", stage: "downloading" });
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.fetchStepMs * (MOCK_SCREEN_TIMING.fetchSteps + 1) + 1500);
    expect(latest?.tools.state).toBe("ready");
    expect(latest?.adb).toMatchObject({ state: "running", port: 5037, shared: true });
    expect(latest?.devices[PHONE]?.readiness).toEqual({ state: "ready", connection: "wireless" });
    expect(latest?.devices[TABLET]?.readiness).toMatchObject({ state: "not_connected", route: "cable" });
    expect(notices).toEqual([expect.objectContaining({ kind: "worker_offer", device_id: PHONE })]);
  });

  it("fails a download when asked to, and can try again", async () => {
    const s = await make();
    s.setFailNextDownload(true);
    await s.fetchTools();
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.fetchStepMs * MOCK_SCREEN_TIMING.fetchSteps);
    expect(latest?.tools.state).toBe("failed");
    await s.fetchTools();
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.fetchStepMs * (MOCK_SCREEN_TIMING.fetchSteps + 4) + 1000);
    expect(latest?.tools.state).toBe("ready");
  });

  it("pairs the phone with the code from its dialog", async () => {
    const s = await make("phone-off");
    expect(latest?.devices[PHONE]?.readiness).toMatchObject({ state: "not_connected", route: "wireless" });
    s.setPhoneLink("pairing");
    const found = s.discover();
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.discoverMs);
    expect((await found).map((x) => x.kind)).toEqual(["pairing", "connect"]);
    const wrong = s.pair("10.0.0.27:40111", "111111");
    const wrongDone = expect(wrong).rejects.toThrow(/Pairing failed/);
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.pairMs);
    await wrongDone;
    const right = s.pair("10.0.0.27:40111", "123 456");
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.pairMs);
    expect(await right).toMatchObject({ connected: "10.0.0.27:37013" });
    expect(latest?.devices[PHONE]?.readiness.state).toBe("ready");
  });

  it("opens a session, switches its input mode, and says when its window was closed", async () => {
    const s = await make("ready");
    await s.start(PHONE);
    expect(latest?.devices[PHONE]?.session).toMatchObject({ phase: "starting", window_open: false, input_mode: "touch" });
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.openMs);
    expect(latest?.devices[PHONE]?.session).toMatchObject({ phase: "running", window_open: true });
    const sw = s.setInputMode(PHONE, "mouse");
    await settle();
    expect(latest?.devices[PHONE]?.session).toMatchObject({ phase: "switching", switching_to: "mouse" });
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.switchMs);
    expect(await sw).toMatchObject({ from: "touch", to: "mouse" });
    expect(latest?.devices[PHONE]?.session?.input_mode).toBe("mouse");
    expect(latest?.devices[PHONE]?.prefs.input_mode).toBe("mouse");
    s.simulateWindowClosed(PHONE);
    expect(latest?.devices[PHONE]?.session).toBeNull();
    expect(latest?.devices[PHONE]?.last_end?.reason).toBe("window_closed");
    expect(notices.filter((n) => n.kind === "session_ended")).toHaveLength(0);
  });

  it("ends a session when the device drops, and says so", async () => {
    const s = await make("session");
    s.setPhoneLink("off");
    expect(latest?.devices[PHONE]?.session).toBeNull();
    expect(latest?.devices[PHONE]?.last_end?.reason).toBe("device_disconnected");
    expect(notices.map((n) => n.kind)).toContain("session_ended");
  });

  it("restarts an open session to apply a changed option", async () => {
    const s = await make("session");
    const done = s.setOptions(PHONE, { audio: false });
    await settle();
    expect(latest?.devices[PHONE]?.session?.restarting).toBe(true);
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.openMs + 400);
    await done;
    expect(latest?.devices[PHONE]?.session).toMatchObject({ restarting: false, audio: false });
  });

  it("lets the user say which device an unrecognised one is", async () => {
    const s = await make("tablet-unknown");
    const r = latest?.devices[TABLET]?.readiness;
    expect(r).toMatchObject({ state: "not_connected" });
    if (r?.state !== "not_connected") throw new Error("expected not_connected");
    expect(r.candidates).toEqual([expect.objectContaining({ label: "HUAWEI SLG-W09", assignable: true })]);
    await s.assign(TABLET, r.candidates[0]!.serial);
    expect(latest?.devices[TABLET]).toMatchObject({ readiness: { state: "ready", connection: "usb" }, match_source: "manual" });
  });

  it("waits for Allow on a plugged-in tablet", async () => {
    await make("tablet-prompt");
    expect(latest?.devices[TABLET]?.readiness).toMatchObject({ state: "unauthorized", connection: "usb" });
  });

  it("starts the phone's worker, and the tablet's app is too old for one", async () => {
    const s = await make("ready");
    const started = s.workerStart(PHONE);
    await settle();
    expect(latest?.devices[PHONE]?.worker.state).toBe("starting");
    await vi.advanceTimersByTimeAsync(MOCK_SCREEN_TIMING.workerMs);
    expect(await started).toMatchObject({ outcome: "started" });
    expect(latest?.devices[PHONE]?.worker.state).toBe("running");
    expect(await s.workerStart(TABLET)).toMatchObject({ outcome: "did_not_start", app_version: "0.2.0" });
  });

  it("refuses the wireless-debugging grant on ColorOS until the developer option is on", async () => {
    const s = await make("ready");
    const first = s.wirelessGrant(PHONE);
    await vi.advanceTimersByTimeAsync(600);
    expect(await first).toMatchObject({ outcome: "needs_developer_option" });
    expect(latest?.devices[PHONE]?.wireless).toMatchObject({ granted: false, last_grant: { outcome: "needs_developer_option" } });
    s.simulateDeveloperOption();
    const second = s.wirelessGrant(PHONE);
    await vi.advanceTimersByTimeAsync(600);
    expect(await second).toEqual({ outcome: "granted" });
    expect(latest?.devices[PHONE]?.wireless?.granted).toBe(true);
  });

  it("shows another adb version in the way, and a separate connection clears it", async () => {
    const s = await make("conflict");
    expect(latest?.devices[PHONE]?.readiness.state).toBe("adb_problem");
    const snap = await s.updateSettings({ adb_server: "own" });
    expect(snap.adb).toMatchObject({ state: "running", port: 5038, shared: false });
    expect(snap.devices[PHONE]?.readiness.state).toBe("ready");
  });
});
