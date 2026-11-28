import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LiveStartError, type LiveSource, type PlayerHandle, type SourceStatus } from "./players";
import { LiveStore, type DeviceInfo, type PopoutHost } from "./liveStore";

class FakeCanvas {
  remove() {}
}

/** A source whose streams the test drives by hand. */
function fakeSource() {
  const started: { id: string; status: (s: SourceStatus) => void; player: PlayerHandle & { mode: string; actions: string[]; destroyed: boolean; power: boolean | null } }[] = [];
  const stopped: string[] = [];
  let failWith: string | null = null;
  const source: LiveSource = {
    kind: "real",
    async start(id, _canvas, opts, onStatus) {
      if (failWith) {
        const k = failWith;
        failWith = null;
        throw new LiveStartError("no", k);
      }
      const player = { mode: opts.mode as string, actions: [] as string[], destroyed: false, power: null as boolean | null, setInputMode(m: string) { this.mode = m; }, action(a: string) { this.actions.push(a); }, setScreenPower(on: boolean) { this.power = on; }, async enableAudio() { return "running"; }, destroy() { this.destroyed = true; } };
      started.push({ id, status: onStatus, player: player as never });
      return { streamId: `s-${id}-${started.length}`, player: player as never };
    },
    async stop(streamId) {
      stopped.push(streamId);
    },
  };
  return { source, started, stopped, fail: (k: string) => (failWith = k) };
}

const playing = (w = 1080, h = 2400): SourceStatus => ({ state: "playing", message: null, width: w, height: h, deviceAwake: true, pointerLocked: false, inputMode: "touch" });
const info: DeviceInfo = { name: "Pixel phone", kind: "phone" };

describe("live sessions", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["setTimeout", "setInterval", "clearTimeout", "clearInterval", "Date"] });
    (globalThis as unknown as { document: unknown }).document = { createElement: () => new FakeCanvas(), documentElement: { dataset: {} } };
    (globalThis as unknown as { window: unknown }).window = globalThis;
    (globalThis as unknown as { localStorage: unknown }).localStorage = { getItem: () => null, setItem: () => {} };
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("goes off, starting, on, and wakes once", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.open("d", info);
    expect(live.view("d").phase).toBe("starting");
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status(playing());
    expect(live.view("d")).toMatchObject({ phase: "on", wake: 1, size: { w: 1080, h: 2400 } });
    f.started[0]!.status({ ...playing(), deviceAwake: false });
    expect(live.view("d").asleep).toBe(true);
    expect(live.view("d").wake).toBe(1);
  });

  it("joining a stream whose device is asleep says its screen is off, then wakes with the first picture", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status({ ...playing(), state: "waiting", deviceAwake: null });
    expect(live.view("d").phase).toBe("starting");
    f.started[0]!.status({ ...playing(), state: "waiting", deviceAwake: false });
    expect(live.view("d")).toMatchObject({ phase: "on", asleep: true, wake: 0 });
    f.started[0]!.status(playing());
    expect(live.view("d")).toMatchObject({ phase: "on", asleep: false, wake: 1 });
  });

  it("opening twice while starting starts one stream", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.open("d", info);
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    expect(f.started).toHaveLength(1);
  });

  it("retries three times after a loss (4, 8, 16 s), then says it could not get the screen back", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status(playing());
    f.started[0]!.status({ ...playing(), state: "ended", message: "The device disconnected." });
    expect(live.view("d")).toMatchObject({ phase: "lost", retryIn: 4, attempt: 1 });
    await vi.advanceTimersByTimeAsync(1000);
    expect(live.view("d").retryIn).toBe(3);
    await vi.advanceTimersByTimeAsync(3000);
    expect(f.started).toHaveLength(2);
    f.started[1]!.status({ ...playing(), state: "ended", message: "again" });
    expect(live.view("d")).toMatchObject({ phase: "lost", retryIn: 8, attempt: 2 });
    await vi.advanceTimersByTimeAsync(8000);
    f.started[2]!.status({ ...playing(), state: "error", message: "again" });
    expect(live.view("d")).toMatchObject({ phase: "lost", retryIn: 16, attempt: 3 });
    await vi.advanceTimersByTimeAsync(16000);
    f.started[3]!.status({ ...playing(), state: "ended", message: "gone" });
    expect(live.view("d")).toMatchObject({ phase: "failed", message: "gone" });
    // Try again starts over.
    live.retry("d");
    await vi.advanceTimersByTimeAsync(0);
    f.started[4]!.status(playing());
    expect(live.view("d")).toMatchObject({ phase: "on", attempt: 0 });
  });

  it("does not retry what waiting cannot fix", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    f.fail("no_tools");
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    expect(live.view("d")).toMatchObject({ phase: "failed", errorKind: "no_tools" });
  });

  it("stops the stream when the page closes, and ignores the player's own end", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status(playing());
    live.close("d");
    expect(f.started[0]!.player.destroyed).toBe(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(f.stopped).toEqual(["s-d-1"]);
    expect(live.view("d").phase).toBe("off");
  });

  it("switches the pointer and keeps the screen dark through the player, and remembers them", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status(playing());
    live.setMode("d", "mouse");
    live.setDark("d", true);
    live.action("d", "home");
    expect(f.started[0]!.player.mode).toBe("mouse");
    expect(f.started[0]!.player.power).toBe(false);
    expect(f.started[0]!.player.actions).toEqual(["home"]);
    expect(live.view("d")).toMatchObject({ mode: "mouse", dark: true });
  });

  it("restarts the stream to carry sound", async () => {
    const f = fakeSource();
    const live = new LiveStore(f.source, null);
    live.setSound("d", false);
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status(playing());
    live.setSound("d", true);
    await vi.advanceTimersByTimeAsync(0);
    expect(f.stopped).toEqual(["s-d-1"]);
    expect(f.started).toHaveLength(2);
  });

  it("hands the stream to a pop-out window without stopping it, and follows the window closing", async () => {
    const f = fakeSource();
    let closed: (id: string, dock: boolean) => void = () => {};
    const opened: string[] = [];
    const host: PopoutHost = {
      native: true,
      async open(id) {
        opened.push(id);
      },
      async focus() {},
      async close() {},
      async list() {
        return [];
      },
      async onClosed(fn) {
        closed = fn;
        return () => {};
      },
    };
    const live = new LiveStore(f.source, host);
    const docked: string[] = [];
    await live.attach((id) => docked.push(id));
    live.open("d", info);
    await vi.advanceTimersByTimeAsync(0);
    f.started[0]!.status(playing());
    await live.popOut("d", info);
    expect(opened).toEqual(["d"]);
    expect(f.stopped).toEqual([]);
    expect(live.view("d")).toMatchObject({ popped: true, phase: "off" });
    // A popped-out device's page does not start a second session.
    live.open("d", info);
    expect(f.started).toHaveLength(1);
    closed("d", true);
    expect(live.view("d").popped).toBe(false);
    expect(docked).toEqual(["d"]);
  });
});

describe("closing a pop-out window", () => {
  beforeEach(() => {
    (globalThis as unknown as { document: unknown }).document = { createElement: () => new FakeCanvas(), documentElement: { dataset: {} } };
    (globalThis as unknown as { window: unknown }).window = globalThis;
    (globalThis as unknown as { localStorage: unknown }).localStorage = { getItem: () => null, setItem: () => {} };
  });

  it("holds the page's screen until asked, and forgets that when the page closes", async () => {
    let closed: (id: string, dock: boolean) => void = () => {};
    const host: PopoutHost = { native: true, open: async () => {}, focus: async () => {}, close: async () => {}, list: async () => [], onClosed: async (fn) => ((closed = fn), () => {}) };
    const live = new LiveStore(fakeSource().source, host);
    await live.attach(() => {});
    await live.popOut("d", info);
    closed("d", false);
    expect(live.view("d")).toMatchObject({ popped: false, held: true, phase: "off" });
    live.close("d");
    expect(live.view("d").held).toBe(false);
    closed("d", true);
    expect(live.view("d").held).toBe(false);
  });
});
