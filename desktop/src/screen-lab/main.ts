// The screen lab (debug builds): one or two live screens with their controls and live
// statistics, the web view's decoding support, and a benchmark of the delivery paths
// (WebSocket against Tauri's IPC channel). Plain DOM on purpose: it exercises the player module
// exactly as the new interface will, without the app's React components.
//
// Automatic runs: when the app is started with AXIHUB_SCREEN_LAB_AUTO set to a JSON plan, the lab
// runs it and writes a report through `dev_lab_report` (see `AutoPlan`).

import { Channel, invoke } from "@tauri-apps/api/core";
import { probeDecodeSupport, ScreenPlayer, startLiveScreen, stopLiveScreen, type DrawnFrame, type PlayerStats, type PlayerStatus } from "../screen-player";
import type { DeviceAction, InputMode } from "../screen-player/wire";

type Profile = "full" | "preview";

type AutoSlot = { device: string; profile: Profile; options?: Record<string, unknown> };
type AutoPlan = {
  slots: AutoSlot[];
  warmup_s?: number;
  measure_s?: number;
  /** Harmless input to prove the path and time input to picture: volume down then up. */
  volume_test?: boolean;
  /** A short drag in the lower middle of the screen (does not unlock a lock screen). */
  swipe_test?: boolean;
  screen_off_test?: boolean;
  mouse_test?: boolean;
  /** Rotate the device, check the picture comes back in the new size, rotate back. */
  rotate_test?: boolean;
  bench?: boolean;
  /** Start the slots this many seconds apart instead of together (a viewer joining a running stream). */
  stagger_s?: number;
  /** Device ids to open in scrcpy's own viewer window (the app's pop-out, `screen_start`) once the
   * live screens play; closed again at the end. */
  popouts?: string[];
  /** Stop the streams at the end (default true). */
  stop?: boolean;
};

const css = `
:root { font: 13px/1.4 system-ui, sans-serif; color-scheme: light dark; }
body { margin: 0; padding: 12px; background: Canvas; color: CanvasText; }
h1 { font-size: 16px; margin: 0 0 8px; }
h2 { font-size: 14px; margin: 16px 0 6px; }
.row { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; margin: 4px 0; }
.slots { display: flex; gap: 16px; flex-wrap: wrap; }
.slot { border: 1px solid color-mix(in srgb, CanvasText 25%, transparent); border-radius: 8px; padding: 8px; min-width: 300px; }
canvas { display: block; background: #111; border-radius: 6px; outline: none; }
canvas:focus { box-shadow: 0 0 0 2px #3b82f6; }
canvas.full { width: 360px; height: 720px; }
canvas.preview { width: 160px; height: 320px; }
pre { font: 11px/1.35 ui-monospace, monospace; margin: 6px 0 0; white-space: pre-wrap; max-width: 420px; }
button, select { font: inherit; }
#log { max-height: 220px; overflow: auto; }
table { border-collapse: collapse; font: 12px ui-monospace, monospace; }
td, th { border: 1px solid color-mix(in srgb, CanvasText 25%, transparent); padding: 2px 6px; text-align: right; }
`;

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> & { text?: string } = {}, ...children: (Node | string)[]) => {
  const e = document.createElement(tag);
  const { text, ...rest } = props;
  Object.assign(e, rest);
  if (text !== undefined) e.textContent = text;
  for (const c of children) e.append(c);
  return e;
};

const logBox = el("pre", { id: "log" });
function log(msg: string) {
  const line = `${new Date().toISOString().slice(11, 23)} ${msg}`;
  logBox.textContent = `${line}\n${logBox.textContent ?? ""}`.slice(0, 20000);
  console.log(`[lab] ${msg}`);
}

const now = () => performance.timeOrigin + performance.now();
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
const r1 = (v: number) => Math.round(v * 10) / 10;

type AdbDevice = { serial: string; label: string; state: string; connection: string };

async function adbDevices(): Promise<AdbDevice[]> {
  try {
    const s = await invoke<{ adb_devices: AdbDevice[] }>("screen_state");
    return s.adb_devices;
  } catch (e) {
    log(`screen_state: ${JSON.stringify(e)}`);
    return [];
  }
}

// ---------------------------------------------------------------- a slot

class Slot {
  readonly root: HTMLDivElement;
  private readonly canvas = el("canvas", { className: "full", tabIndex: 0 });
  private readonly device = el("select");
  private readonly profile = el("select");
  private readonly statusLine = el("div", { text: "idle" });
  private readonly statsBox = el("pre");
  player: ScreenPlayer | null = null;
  streamId: string | null = null;
  startedAt = 0;
  firstFrameMs: number | null = null;
  lastStats: PlayerStats | null = null;
  lastStatus: PlayerStatus | null = null;
  readonly statsLog: PlayerStats[] = [];
  private frameWaiters: { after: number; resolve: (f: DrawnFrame | null) => void }[] = [];

  constructor(readonly name: string) {
    for (const p of ["full", "preview"]) this.profile.append(el("option", { value: p, text: p }));
    this.profile.onchange = () => (this.canvas.className = this.profile.value);
    const btn = (text: string, fn: () => void) => el("button", { text, onclick: fn });
    const act = (text: string, a: DeviceAction) => btn(text, () => this.player?.action(a));
    this.root = el(
      "div",
      { className: "slot" },
      el("strong", { text: `Screen ${name}` }),
      el("div", { className: "row" }, this.device, this.profile, btn("Start", () => void this.start()), btn("Stop", () => void this.stop())),
      el(
        "div",
        { className: "row" },
        btn("Touch", () => this.player?.setInputMode("touch")),
        btn("Mouse", () => this.player?.setInputMode("mouse")),
        act("Back", "back"),
        act("Home", "home"),
        act("Apps", "app_switch"),
        act("Vol-", "volume_down"),
        act("Vol+", "volume_up"),
        act("Rotate", "rotate"),
        act("Power", "power"),
        btn("Screen off", () => this.player?.setScreenPower(false)),
        btn("Screen on", () => this.player?.setScreenPower(true)),
        act("Key frame", "key_frame"),
        btn("Sound", () => void this.player?.enableAudio().then((st) => log(`${name}: sound ${st}`))),
        btn("Clipboard?", () =>
          void this.player?.getClipboard().then(
            (t) => log(`${name}: device clipboard has ${t.length} characters`),
            (e) => log(`${name}: clipboard: ${String(e)}`),
          ),
        ),
      ),
      this.canvas,
      this.statusLine,
      this.statsBox,
    );
  }

  setDevices(list: AdbDevice[], keep?: string) {
    const current = keep ?? this.device.value;
    this.device.replaceChildren(...list.map((d) => el("option", { value: `adb:${d.serial}`, text: `${d.label} (${d.connection}, ${d.state})` })));
    if (current) this.device.value = current;
  }

  async start(device = this.device.value, profile = this.profile.value as Profile, options: Record<string, unknown> = {}) {
    await this.stop();
    if (!device) return log(`${this.name}: no device chosen`);
    this.profile.value = profile;
    this.canvas.className = profile;
    this.firstFrameMs = null;
    this.statsLog.length = 0;
    this.startedAt = now();
    log(`${this.name}: starting ${profile}`);
    let started;
    try {
      started = await startLiveScreen(device, profile, options);
    } catch (e) {
      log(`${this.name}: start failed: ${JSON.stringify(e)}`);
      return;
    }
    this.streamId = started.stream.stream_id;
    this.player = new ScreenPlayer({
      canvas: this.canvas,
      url: started.url,
      interactive: profile === "full",
      audio: options.audio === true,
      pixelRatio: profile === "preview" ? 1 : 0,
      onStatus: (s) => {
        this.lastStatus = s;
        this.statusLine.textContent = `${s.state}${s.message ? `: ${s.message}` : ""} · ${s.width}x${s.height} · ${s.inputMode}${s.pointerLocked ? " (captured, Esc releases)" : ""} · screen ${s.screenOn ? "on" : "off"} · device ${s.deviceAwake === null ? "?" : s.deviceAwake ? "awake" : "asleep"}`;
        if (s.state === "ended" || s.state === "error") log(`${this.name}: ${s.state}: ${s.message ?? ""}`);
      },
      onStats: (st) => {
        this.lastStats = st;
        this.statsLog.push(st);
        this.statsBox.textContent = formatStats(st, this.firstFrameMs);
      },
      onFrame: (f) => {
        if (this.firstFrameMs === null) {
          this.firstFrameMs = f.drawnMs - this.startedAt;
          log(`${this.name}: first frame drawn ${Math.round(this.firstFrameMs)} ms after start (${f.width}x${f.height})`);
        }
        this.frameWaiters = this.frameWaiters.filter((w) => {
          if (f.drawnMs > w.after) {
            w.resolve(f);
            return false;
          }
          return true;
        });
      },
    });
    this.player.start();
  }

  /** The next frame drawn after `after` (or null after `timeoutMs`). */
  nextFrame(after: number, timeoutMs = 3000): Promise<DrawnFrame | null> {
    return new Promise((resolve) => {
      this.frameWaiters.push({ after, resolve });
      setTimeout(() => resolve(null), timeoutMs);
    });
  }

  async stop() {
    this.player?.destroy();
    this.player = null;
    if (this.streamId) {
      const id = this.streamId;
      this.streamId = null;
      await stopLiveScreen(id).catch((e) => log(`${this.name}: stop: ${JSON.stringify(e)}`));
      log(`${this.name}: stopped`);
    }
  }

  get canvasEl() {
    return this.canvas;
  }
}

function formatStats(s: PlayerStats, ttff: number | null): string {
  const sm = (x: { avg: number; p95: number }) => `${r1(x.avg)} avg / ${r1(x.p95)} p95`;
  return [
    `video        ${s.width}x${s.height} ${s.codec ?? "?"} (${s.acceleration})`,
    `first frame  ${ttff === null ? "-" : `${Math.round(ttff)} ms after start`}`,
    `fps          ${r1(s.receivedFps)} received, ${r1(s.decodedFps)} decoded, ${r1(s.drawnFps)} drawn`,
    `bitrate      ${Math.round(s.kbps)} kbit/s`,
    `decode       ${sm(s.decodeMs)} ms (queue ${s.decodeQueue})`,
    `shell->page  ${sm(s.shellToPageMs)} ms`,
    `on this PC   ${sm(s.pcLatencyMs)} ms (socket read to drawn)`,
    `jitter       ${r1(s.arrivalJitterMs)} ms (arrival vs device clock, 1 s window)`,
    `rtt          ${s.rttMs === null ? "-" : r1(s.rttMs)} ms page<->shell`,
    `frames       ${s.framesDecoded} decoded, ${s.framesDrawn} drawn, ${s.keyFrames} key`,
    `dropped      ${s.dropped} not decoded, ${s.replacedBeforeDraw} replaced before drawing, ${s.decodeErrors} errors`,
  ].join("\n");
}

// ---------------------------------------------------------------- delivery benchmark

type BenchResult = { path: string; size: number; count: number; interval: number; received: number; seconds: number; msgsPerS: number; mbPerS: number; latAvg: number; latP95: number; latMax: number };

function summarise(path: string, size: number, count: number, interval: number, lat: number[], seconds: number, bytes: number): BenchResult {
  const s = [...lat].sort((a, b) => a - b);
  const avg = s.reduce((a, b) => a + b, 0) / Math.max(1, s.length);
  return {
    path,
    size,
    count,
    interval,
    received: s.length,
    seconds: r1(seconds),
    msgsPerS: Math.round(s.length / seconds),
    mbPerS: r1(bytes / seconds / 1e6),
    latAvg: r1(avg),
    latP95: r1(s[Math.floor(s.length * 0.95)] ?? 0),
    latMax: r1(s[s.length - 1] ?? 0),
  };
}

const stamp = (buf: ArrayBuffer) => new DataView(buf).getFloat64(8, true);

async function benchWs(size: number, count: number, interval: number): Promise<BenchResult> {
  const url = await invoke<string>("dev_live_bench_url", { size, count, interval_ms: interval });
  return new Promise((resolve) => {
    const ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";
    const lat: number[] = [];
    let bytes = 0;
    let t0 = 0;
    const finish = () => {
      ws.close();
      resolve(summarise("websocket", size, count, interval, lat, (now() - t0) / 1000, bytes));
    };
    ws.onmessage = (e) => {
      if (typeof e.data === "string") return finish();
      const buf = e.data as ArrayBuffer;
      if (!t0) t0 = now();
      lat.push(now() - stamp(buf));
      bytes += buf.byteLength;
    };
    setTimeout(finish, 30000);
  });
}

async function benchChannel(size: number, count: number, interval: number): Promise<BenchResult> {
  const lat: number[] = [];
  let bytes = 0;
  let t0 = 0;
  const ch = new Channel<ArrayBuffer>();
  ch.onmessage = (buf) => {
    if (!t0) t0 = now();
    lat.push(now() - stamp(buf));
    bytes += buf.byteLength;
  };
  await invoke("dev_live_bench_channel", { on_message: ch, size, count, interval_ms: interval });
  // Messages may still be on their way after the command returns.
  const deadline = now() + 10000;
  while (lat.length < count && now() < deadline) await sleep(20);
  return summarise("ipc channel", size, count, interval, lat, (now() - t0) / 1000, bytes);
}

async function runBench(out: HTMLElement): Promise<BenchResult[]> {
  const cases: [number, number, number][] = [
    [1_000, 600, 0],
    [30_000, 600, 0],
    [200_000, 100, 0],
    [30_000, 300, 16],
    [8_000, 300, 16],
  ];
  const results: BenchResult[] = [];
  out.textContent = "running...";
  for (const [size, count, interval] of cases) {
    results.push(await benchWs(size, count, interval));
    await sleep(300);
    results.push(await benchChannel(size, count, interval));
    await sleep(300);
  }
  const head = ["path", "size B", "count", "every ms", "received", "s", "msg/s", "MB/s", "lat avg ms", "lat p95", "lat max"];
  out.replaceChildren(
    el(
      "table",
      {},
      el("tr", {}, ...head.map((h) => el("th", { text: h }))),
      ...results.map((r) =>
        el(
          "tr",
          {},
          ...[r.path, r.size, r.count, r.interval, r.received, r.seconds, r.msgsPerS, r.mbPerS, r.latAvg, r.latP95, r.latMax].map((v) => el("td", { text: String(v) })),
        ),
      ),
    ),
  );
  return results;
}

// ---------------------------------------------------------------- page

async function main() {
  document.head.append(el("style", { textContent: css }));
  const root = document.getElementById("lab")!;
  const support = el("pre", { text: "probing..." });
  const devicesBtn = el("button", { text: "Refresh devices" });
  const slots = [new Slot("A"), new Slot("B")];
  const benchOut = el("div");
  const benchBtn = el("button", { text: "Run delivery benchmark" });
  root.append(
    el("h1", { text: "AxiHub screen lab (debug build)" }),
    support,
    el("div", { className: "row" }, devicesBtn),
    el("div", { className: "slots" }, ...slots.map((s) => s.root)),
    el("h2", { text: "Delivery path benchmark" }),
    el("div", { className: "row" }, benchBtn),
    benchOut,
    el("h2", { text: "Log" }),
    logBox,
  );
  const probe = await probeDecodeSupport();
  support.textContent = `user agent: ${navigator.userAgent}\nWebCodecs: ${probe.webcodecs} · H.264 hardware: ${probe.hardware} · software: ${probe.software} · AVC format with description: ${probe.avcFormat}\npointer lock: ${"requestPointerLock" in HTMLElement.prototype}`;
  const refresh = async () => {
    const list = await adbDevices();
    slots.forEach((s, i) => s.setDevices(list, list[i]?.serial ? `adb:${list[i]!.serial}` : undefined));
    log(`${list.length} adb device(s)`);
  };
  devicesBtn.onclick = () => void refresh();
  benchBtn.onclick = () => void runBench(benchOut).then((r) => log(`bench done: ${r.length} runs`));
  await refresh();

  const plan = await invoke<AutoPlan | null>("dev_lab_plan").catch(() => null);
  if (plan) await runPlan(plan, slots, probe, benchOut);
}

async function cpuNow(): Promise<{ app_ms: number; webview_ms: number; cores: number; t: number }> {
  const c = await invoke<{ app_ms: number; webview_ms: number; cores: number }>("dev_cpu_times");
  return { ...c, t: now() };
}

async function runPlan(plan: AutoPlan, slots: Slot[], probe: unknown, benchOut: HTMLElement) {
  log(`automatic run: ${JSON.stringify(plan)}`);
  const report: Record<string, unknown> = { started: new Date().toISOString(), userAgent: navigator.userAgent, decodeSupport: probe, plan: { ...plan, slots: plan.slots.map((s) => ({ profile: s.profile, options: s.options })) } };
  try {
    if (plan.bench) report.bench = await runBench(benchOut);
    const idle0 = await cpuNow();
    await sleep(3000);
    const idle1 = await cpuNow();
    report.cpu_idle = cpuDelta(idle0, idle1);
    const active = plan.slots.slice(0, slots.length).map((s, i) => ({ plan: s, slot: slots[i]! }));
    if (plan.stagger_s) {
      for (const [i, { plan: p, slot }] of active.entries()) {
        if (i > 0) await sleep(plan.stagger_s * 1000);
        await slot.start(p.device, p.profile, p.options ?? {});
      }
    } else {
      await Promise.all(active.map(({ plan: p, slot }) => slot.start(p.device, p.profile, p.options ?? {})));
    }
    // Wait for every first frame (up to 20 s).
    const t = now();
    while (active.some(({ slot }) => slot.firstFrameMs === null) && now() - t < 20000) await sleep(50);
    if (plan.popouts?.length) {
      const opened: Record<string, unknown> = {};
      for (const id of plan.popouts) {
        const t0 = now();
        try {
          await invoke("screen_start", { device_id: id });
          opened[id.length > 12 ? `device ${Object.keys(opened).length + 1}` : id] = { started_ms: Math.round(now() - t0) };
        } catch (e) {
          opened[`device ${Object.keys(opened).length + 1}`] = { error: JSON.stringify(e) };
        }
      }
      await sleep(4000);
      const st = await invoke<{ test_sessions: Record<string, { phase: string; window_open: boolean; issues: unknown[] }> }>("screen_state");
      report.popouts = { opened, sessions: Object.values(st.test_sessions).map((v) => ({ phase: v.phase, window_open: v.window_open, issues: v.issues.length })) };
    }
    await sleep((plan.warmup_s ?? 3) * 1000);
    const c0 = await cpuNow();
    const statsFrom = active.map(({ slot }) => slot.statsLog.length);
    await sleep((plan.measure_s ?? 10) * 1000);
    const c1 = await cpuNow();
    const statsTo = active.map(({ slot }) => slot.statsLog.length);
    const perSlot: Record<string, unknown>[] = [];
    for (const [i, { plan: p, slot }] of active.entries()) {
      const window = slot.statsLog.slice(statsFrom[i], statsTo[i]);
      const tests: Record<string, unknown> = {};
      const player = slot.player;
      if (player && p.profile === "full") {
        if (plan.volume_test) {
          await sleep(1500);
          tests.volume_down_to_picture_ms = await timed(slot, () => player.action("volume_down"));
          await sleep(1500);
          tests.volume_up_to_picture_ms = await timed(slot, () => player.action("volume_up"));
          await sleep(1500);
        }
        if (plan.swipe_test && slot.lastStatus) {
          const { width: w, height: h } = slot.lastStatus;
          await sleep(800);
          const t0 = now();
          const next = slot.nextFrame(t0);
          player.send({ t: "touch", a: "down", id: 0, x: Math.round(w / 2), y: Math.round(h * 0.8), w, h, p: 1 });
          for (let k = 1; k <= 4; k++) {
            await sleep(16);
            player.send({ t: "touch", a: "move", id: 0, x: Math.round(w / 2), y: Math.round(h * (0.8 - 0.01 * k)), w, h, p: 1 });
          }
          player.send({ t: "touch", a: "up", id: 0, x: Math.round(w / 2), y: Math.round(h * 0.76), w, h, p: 0 });
          const f = await next;
          tests.swipe_to_picture_ms = f ? r1(f.drawnMs - t0) : null;
          await sleep(1500);
        }
        if (plan.mouse_test) {
          player.setInputMode("mouse" as InputMode);
          await sleep(800);
          const t0 = now();
          const next = slot.nextFrame(t0);
          for (let k = 0; k < 10; k++) {
            player.send({ t: "hid_mouse", b: 0, dx: 8, dy: 0 });
            await sleep(16);
          }
          const f = await next;
          tests.mouse_move_to_picture_ms = f ? r1(f.drawnMs - t0) : null;
          for (let k = 0; k < 10; k++) {
            player.send({ t: "hid_mouse", b: 0, dx: -8, dy: 0 });
            await sleep(16);
          }
          await sleep(500);
          player.setInputMode("touch");
          await sleep(800);
          tests.mode_after = slot.lastStatus?.inputMode;
        }
        if (plan.rotate_test) {
          const before = { w: slot.lastStatus?.width ?? 0, h: slot.lastStatus?.height ?? 0 };
          const t0 = now();
          player.action("rotate");
          let rotated: DrawnFrame | null = null;
          while (now() - t0 < 5000) {
            const f = await slot.nextFrame(now(), 5000 - (now() - t0));
            if (f && f.width === before.h && f.height === before.w) {
              rotated = f;
              break;
            }
            if (!f) break;
          }
          tests.rotate = { from: `${before.w}x${before.h}`, to: rotated ? `${rotated.width}x${rotated.height}` : null, ms_to_new_picture: rotated ? r1(rotated.drawnMs - t0) : null };
          await sleep(1000);
          player.action("rotate");
          await sleep(1500);
        }
        if (plan.screen_off_test) {
          player.setScreenPower(false);
          await sleep(2000);
          const off = slot.lastStatus?.screenOn;
          player.setScreenPower(true);
          await sleep(1500);
          tests.screen_off = { reported_off: off === false, reported_on_after: slot.lastStatus?.screenOn === true, still_playing: slot.lastStatus?.state === "playing" };
        }
      }
      perSlot.push({
        profile: p.profile,
        first_frame_ms: slot.firstFrameMs === null ? null : Math.round(slot.firstFrameMs),
        viewers: slot.lastStatus?.stream?.viewers ?? null,
        stats_seconds: slot.statsLog.length,
        fps_series: slot.statsLog.map((x) => Math.round(x.decodedFps)),
        audio: slot.lastStats?.audio ?? null,
        decoded_total: slot.lastStats?.framesDecoded ?? null,
        decode_errors_total: slot.lastStats?.decodeErrors ?? null,
        dropped_total: slot.lastStats?.dropped ?? null,
        status: slot.lastStatus ? { state: slot.lastStatus.state, message: slot.lastStatus.message, width: slot.lastStatus.width, height: slot.lastStatus.height, deviceAwake: slot.lastStatus.deviceAwake } : null,
        window: aggregate(window),
        last: slot.lastStats,
        tests,
      });
    }
    report.cpu_streaming = cpuDelta(c0, c1);
    report.slots = perSlot;
    if (plan.popouts?.length) {
      const st = await invoke<{ test_sessions: Record<string, { phase: string; window_open: boolean }> }>("screen_state");
      (report.popouts as Record<string, unknown>).at_end = Object.values(st.test_sessions).map((v) => ({ phase: v.phase, window_open: v.window_open }));
      for (const id of plan.popouts) await invoke("screen_stop", { device_id: id }).catch(() => {});
    }
    if (plan.stop !== false) {
      for (const { slot } of active) await slot.stop();
    }
  } catch (e) {
    report.error = String(e);
  }
  report.finished = new Date().toISOString();
  const path = await invoke<string>("dev_lab_report", { report });
  log(`report written: ${path}`);
}

/** Runs `act` and returns the time until the next frame was drawn (input to picture). */
async function timed(slot: Slot, act: () => void): Promise<number | null> {
  const t0 = now();
  act();
  const f = await slot.nextFrame(t0);
  return f ? r1(f.drawnMs - t0) : null;
}

function cpuDelta(a: { app_ms: number; webview_ms: number; cores: number; t: number }, b: { app_ms: number; webview_ms: number; cores: number; t: number }) {
  const wall = b.t - a.t;
  const app = b.app_ms - a.app_ms;
  const web = b.webview_ms - a.webview_ms;
  return {
    wall_ms: Math.round(wall),
    app_percent_of_one_core: r1((app / wall) * 100),
    webview_percent_of_one_core: r1((web / wall) * 100),
    total_percent_of_machine: r1(((app + web) / wall / a.cores) * 100),
    cores: a.cores,
  };
}

function aggregate(stats: PlayerStats[]) {
  if (stats.length === 0) return null;
  const avg = (f: (s: PlayerStats) => number) => r1(stats.reduce((a, s) => a + f(s), 0) / stats.length);
  const max = (f: (s: PlayerStats) => number) => r1(Math.max(...stats.map(f)));
  const last = stats[stats.length - 1]!;
  const first = stats[0]!;
  return {
    seconds: stats.length,
    resolution: `${last.width}x${last.height}`,
    codec: last.codec,
    acceleration: last.acceleration,
    received_fps: avg((s) => s.receivedFps),
    decoded_fps: avg((s) => s.decodedFps),
    drawn_fps: avg((s) => s.drawnFps),
    kbit_per_s: Math.round(avg((s) => s.kbps)),
    decode_ms_avg: avg((s) => s.decodeMs.avg),
    decode_ms_p95_max: max((s) => s.decodeMs.p95),
    shell_to_page_ms_avg: avg((s) => s.shellToPageMs.avg),
    pc_latency_ms_avg: avg((s) => s.pcLatencyMs.avg),
    pc_latency_ms_p95_max: max((s) => s.pcLatencyMs.p95),
    jitter_ms_avg: avg((s) => s.arrivalJitterMs),
    rtt_ms_avg: avg((s) => s.rttMs ?? 0),
    dropped_in_window: last.dropped - first.dropped,
    replaced_in_window: last.replacedBeforeDraw - first.replacedBeforeDraw,
    decode_errors: last.decodeErrors,
  };
}

void main();
