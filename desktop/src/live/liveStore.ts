/**
 * Live screen sessions (design/tabletop/DESIGN.md 5.3 and 5.7): one per device, running in exactly one place.
 *
 * - Opening a device's page starts its session there; leaving the page stops it, unless it has been popped
 *   out into its own window, where it keeps running on its own.
 * - off -> starting -> on; on -> lost -> (starting | failed); a lost session retries three times (4 s, 8 s,
 *   16 s), then says it could not get the screen back.
 * - The canvas belongs to the session, not to a component, so it survives re-renders and resizing, and can
 *   move between the device page and an in-page pop-out (browser preview) without restarting.
 *
 * The pick of pointer (touch or mouse), sound on this computer and keeping the device's screen dark are
 * remembered per device; Settings › Screen view gives the starting values.
 *
 * Two routes feed the same player (spec/phase3.md 6.1): full control (the adb engine, `source`) and basic
 * view (the device's own AxiHub, `basic`: the core's screen session). A basic session is asked for on the
 * device each time, so it never starts by itself and is not retried: when it ends (declined, no answer,
 * busy, stopped there) it stays "failed" and the page says why from the session.
 */
import type { DeviceAction, InputMode } from "../screen-player";
import { LiveStartError, type LiveSource, type PlayerHandle, type SourceStatus } from "./players";

export type LivePhase = "off" | "starting" | "on" | "lost" | "failed";
export type LiveRoute = "full" | "basic";

export interface LiveView {
  phase: LivePhase;
  /** Its screen is in its own window (the page and the desk show that instead of the stream). */
  popped: boolean;
  /** Its own window was closed (Close, not Back into AxiHub): the page offers the screen again instead of
   * starting it by itself. Cleared when it opens again. */
  held: boolean;
  /** Playing, but the device's own screen is off: no frames come. */
  asleep: boolean;
  pointerLocked: boolean;
  mode: InputMode;
  sound: boolean;
  dark: boolean;
  /** Why it stopped or did not start. */
  message: string | null;
  /** The shell's error kind when it could not start (`no_tools`, `not_connected`, ...). */
  errorKind: string | null;
  /** Seconds until the next automatic try, while lost. */
  retryIn: number | null;
  /** Automatic tries made since it was lost (0 to 3). */
  attempt: number;
  /** Bumped when the first picture of a run arrives: the screen wakes. */
  wake: number;
  /** Video size (changes on rotation). */
  size: { w: number; h: number } | null;
  /** Which route the session runs (or ran) on; null before the first. */
  route: LiveRoute | null;
}

export interface LivePrefs {
  mode: InputMode;
  sound: boolean;
  dark: boolean;
}

export interface DeviceInfo {
  name: string;
  kind: "phone" | "tablet" | "laptop" | "desktop";
  model?: string | null;
}

/** Where pop-outs live: separate windows in the app, or windows drawn over the page in a browser preview. */
export interface PopoutHost {
  readonly native: boolean;
  open(id: string, info: DeviceInfo): Promise<void>;
  focus(id: string): Promise<void>;
  /** Closes the window; its session stops. */
  close(id: string): Promise<void>;
  list(): Promise<string[]>;
  /** A window went away; `dock` when its session moves back into the app. */
  onClosed(fn: (id: string, dock: boolean) => void): Promise<() => void>;
}

const RETRY_S = [4, 8, 16];
const DEFAULTS_KEY = "axihub.screen.defaults";

function readJson<T>(key: string): T | null {
  try {
    const raw = localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : null;
  } catch {
    return null;
  }
}

function writeJson(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    // Storage can be unavailable; the choice then lasts for this run only.
  }
}

/** Settings › Screen view: what a device's session starts with until it has its own choice. */
export function screenDefaults(): LivePrefs {
  return { mode: "touch", sound: true, dark: false, ...readJson<Partial<LivePrefs>>(DEFAULTS_KEY) };
}

export function setScreenDefaults(p: Partial<LivePrefs>) {
  writeJson(DEFAULTS_KEY, { ...screenDefaults(), ...p });
}

export function prefsFor(id: string): LivePrefs {
  return { ...screenDefaults(), ...readJson<Partial<LivePrefs>>(`axihub.live.${id}`) };
}

function savePrefs(id: string, p: LivePrefs) {
  writeJson(`axihub.live.${id}`, p);
}

interface Session {
  id: string;
  info: DeviceInfo;
  route: LiveRoute;
  canvas: HTMLCanvasElement;
  player: PlayerHandle | null;
  streamId: string | null;
  /** Bumped on every start and stop, so callbacks from an older run are ignored. */
  run: number;
  played: boolean;
  /** A start is in flight. */
  starting: boolean;
  /** Stopped on purpose: an "ended" from the player is not a loss. */
  stopping: boolean;
  retryTimer: number;
  tickTimer: number;
  retryAt: number;
}

function initialView(p: LivePrefs): LiveView {
  return {
    phase: "off",
    popped: false,
    held: false,
    asleep: false,
    pointerLocked: false,
    mode: p.mode,
    sound: p.sound,
    dark: p.dark,
    message: null,
    errorKind: null,
    retryIn: null,
    attempt: 0,
    wake: 0,
    size: null,
    route: null,
  };
}

export class LiveStore {
  private views: Record<string, LiveView> = {};
  private readonly sessions = new Map<string, Session>();
  private readonly listeners = new Set<() => void>();
  private unlisten: (() => void) | null = null;

  constructor(
    readonly source: LiveSource,
    readonly popouts: PopoutHost | null,
    readonly basic: LiveSource | null = null,
  ) {}

  /** Starts following pop-out windows (call once, from the main window). */
  async attach(onDock: (id: string) => void): Promise<void> {
    if (!this.popouts) return;
    this.unlisten = await this.popouts.onClosed((id, dock) => {
      // In-page pop-outs share this store's session: closing stops it, docking keeps it for the page.
      if (!this.popouts?.native && !dock) this.close(id);
      this.patch(id, { popped: false, held: !dock });
      if (dock) onDock(id);
    });
    const open = await this.popouts.list().catch(() => [] as string[]);
    for (const id of open) this.patch(id, { popped: true, phase: "off" });
  }

  detach() {
    this.unlisten?.();
    this.unlisten = null;
  }

  getState = (): Record<string, LiveView> => this.views;

  subscribe = (fn: () => void): (() => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };

  view(id: string): LiveView {
    return this.views[id] ?? initialView(prefsFor(id));
  }

  private patch(id: string, p: Partial<LiveView>) {
    const cur = this.view(id);
    const next = { ...cur, ...p };
    if ((Object.keys(p) as (keyof LiveView)[]).every((k) => cur[k] === next[k]) && this.views[id]) return;
    this.views = { ...this.views, [id]: next };
    for (const l of [...this.listeners]) l();
  }

  /** The canvas a running session draws on (to place in the page or a pop-out). */
  canvasOf(id: string): HTMLCanvasElement | null {
    return this.sessions.get(id)?.canvas ?? null;
  }

  isRunning(id: string): boolean {
    const s = this.sessions.get(id);
    return !!s && (s.player !== null || s.retryTimer !== 0);
  }

  // ---------------------------------------------------------------- lifecycle

  /** Starts the device's session here on a route (or keeps the one that runs). */
  open(id: string, info: DeviceInfo, route: LiveRoute = "full") {
    const v = this.view(id);
    if (v.popped && this.popouts?.native) return;
    if (route === "basic" && !this.basic) return;
    let s = this.sessions.get(id);
    if (s && s.route !== route && !s.player && !s.starting) {
      s.canvas.remove();
      this.sessions.delete(id);
      s = undefined;
    }
    if (!s) {
      const canvas = document.createElement("canvas");
      canvas.className = "live-canvas";
      s = { id, info, route, canvas, player: null, streamId: null, run: 0, played: false, starting: false, stopping: false, retryTimer: 0, tickTimer: 0, retryAt: 0 };
      this.sessions.set(id, s);
    }
    s.info = info;
    if (v.held) this.patch(id, { held: false });
    if (s.player || s.retryTimer || s.starting) return;
    this.patch(id, { attempt: 0, route: s.route });
    void this.begin(s);
  }

  private sourceOf(s: Session): LiveSource {
    return s.route === "basic" && this.basic ? this.basic : this.source;
  }

  private async begin(s: Session) {
    this.clearRetry(s);
    const run = ++s.run;
    s.stopping = false;
    s.played = false;
    s.starting = true;
    const v = this.view(s.id);
    this.patch(s.id, { phase: "starting", message: null, errorKind: null, retryIn: null, asleep: false, pointerLocked: false });
    try {
      const started = await this.sourceOf(s).start(s.id, s.canvas, { mode: s.route === "basic" ? "touch" : v.mode, sound: v.sound, dark: v.dark, kind: s.info.kind, name: s.info.name }, (st) => this.onStatus(s, run, st));
      if (run === s.run) s.starting = false;
      if (run !== s.run) {
        // Stopped while it was starting.
        started.player.destroy();
        if (!this.view(s.id).popped) void this.sourceOf(s).stop(started.streamId);
        return;
      }
      s.player = started.player;
      s.streamId = started.streamId;
      if (started.route && started.route !== s.route) {
        s.route = started.route;
        this.patch(s.id, { route: started.route });
      }
    } catch (err) {
      if (run !== s.run) return;
      s.starting = false;
      const e = err instanceof LiveStartError ? err : new LiveStartError(String(err), "failed");
      this.lost(s, e.message, e.kind);
    }
  }

  private onStatus(s: Session, run: number, st: SourceStatus) {
    if (run !== s.run) return;
    const size = st.width && st.height ? { w: st.width, h: st.height } : null;
    switch (st.state) {
      case "connecting":
      case "waiting":
        // Joined a running stream whose device has gone to sleep (a pop-out window, a page opened again): no
        // frame comes until it wakes, so say its screen is off rather than "starting" for ever.
        if (!s.played && st.state === "waiting" && st.deviceAwake === false) this.patch(s.id, { phase: "on", asleep: true, size: size ?? this.view(s.id).size });
        else if (!s.played) this.patch(s.id, { phase: "starting" });
        break;
      case "reconnecting":
        break;
      case "playing": {
        const first = !s.played;
        s.played = true;
        const v = this.view(s.id);
        this.patch(s.id, {
          phase: "on",
          attempt: 0,
          message: null,
          errorKind: null,
          retryIn: null,
          asleep: st.deviceAwake === false,
          pointerLocked: st.pointerLocked,
          size,
          wake: first ? v.wake + 1 : v.wake,
        });
        if (first && v.dark) s.player?.setScreenPower(false);
        break;
      }
      case "ended":
      case "error":
        if (s.stopping) return;
        // Only a web view that cannot decode is final; a refused or dropped connection is worth retrying.
        this.lost(s, st.message ?? "The screen stopped.", st.state === "error" && /decode|webcodecs/i.test(st.message ?? "") ? "player" : null);
        return;
    }
    if (st.state !== "playing") {
      const v = this.view(s.id);
      if (v.pointerLocked !== st.pointerLocked || (size && (!v.size || v.size.w !== size.w || v.size.h !== size.h))) this.patch(s.id, { pointerLocked: st.pointerLocked, size: size ?? v.size });
    } else if (this.view(s.id).asleep !== (st.deviceAwake === false)) {
      this.patch(s.id, { asleep: st.deviceAwake === false });
    }
  }

  /** The stream stopped unexpectedly (or did not start): keep the last picture, try again later. */
  private lost(s: Session, message: string, kind: string | null) {
    s.player?.destroy();
    s.player = null;
    const v = this.view(s.id);
    // Some failures will not go away by waiting: no tools, a web view that cannot decode, no device. A basic
    // session is never asked for again by itself: the device would ask its user again.
    const final = s.route === "basic" || kind === "player" || kind === "no_tools" || kind === "not_connected" || kind === "device_not_ready" || kind === "unsupported";
    if (final || v.attempt >= RETRY_S.length) {
      this.clearRetry(s);
      this.patch(s.id, { phase: "failed", message, errorKind: kind, retryIn: null });
      return;
    }
    const wait = RETRY_S[v.attempt]!;
    s.retryAt = Date.now() + wait * 1000;
    this.patch(s.id, { phase: "lost", message, errorKind: kind, retryIn: wait, attempt: v.attempt + 1 });
    s.tickTimer = window.setInterval(() => {
      const left = Math.max(0, Math.ceil((s.retryAt - Date.now()) / 1000));
      this.patch(s.id, { retryIn: left });
    }, 1000);
    s.retryTimer = window.setTimeout(() => {
      this.clearRetry(s);
      void this.begin(s);
    }, wait * 1000);
  }

  private clearRetry(s: Session) {
    window.clearTimeout(s.retryTimer);
    window.clearInterval(s.tickTimer);
    s.retryTimer = 0;
    s.tickTimer = 0;
  }

  /** Try now (lost) or try again (failed). */
  retry(id: string) {
    const s = this.sessions.get(id);
    if (!s) return;
    if (this.view(id).phase === "failed") this.patch(id, { attempt: 0 });
    s.player?.destroy();
    s.player = null;
    void this.begin(s);
  }

  /** Stops the session here. `keepStream`: the stream itself keeps running for a pop-out window to join. */
  close(id: string, keepStream = false) {
    const s = this.sessions.get(id);
    if (!s) {
      const v = this.views[id];
      if (v && (v.phase !== "off" || v.held)) this.patch(id, { phase: "off", held: false });
      return;
    }
    s.run++;
    s.stopping = true;
    this.clearRetry(s);
    s.player?.destroy();
    s.player = null;
    if (s.streamId && !keepStream) void this.sourceOf(s).stop(s.streamId);
    s.streamId = null;
    s.canvas.remove();
    this.sessions.delete(id);
    this.patch(id, { phase: "off", held: false, message: null, errorKind: null, retryIn: null, asleep: false, pointerLocked: false, attempt: 0 });
  }

  /** Stops every session here (the window is going away). */
  closeAll() {
    for (const id of [...this.sessions.keys()]) this.close(id);
  }

  // ---------------------------------------------------------------- controls

  private savePrefsOf(id: string) {
    const v = this.view(id);
    savePrefs(id, { mode: v.mode, sound: v.sound, dark: v.dark });
  }

  setMode(id: string, mode: InputMode) {
    this.patch(id, { mode });
    this.savePrefsOf(id);
    this.sessions.get(id)?.player?.setInputMode(mode);
  }

  /** Sound needs the stream to carry it, so a running session restarts with it. */
  setSound(id: string, on: boolean) {
    this.patch(id, { sound: on });
    this.savePrefsOf(id);
    const s = this.sessions.get(id);
    if (!s || !s.player) return;
    if (this.source.kind === "mock" || s.route === "basic") return;
    const streamId = s.streamId;
    s.run++;
    s.stopping = true;
    s.player.destroy();
    s.player = null;
    s.streamId = null;
    void (async () => {
      if (streamId) await this.sourceOf(s).stop(streamId);
      if (this.sessions.get(id) === s) void this.begin(s);
    })();
  }

  /** Called from a click, so the web view lets the sound play. */
  enableAudio(id: string) {
    void this.sessions.get(id)?.player?.enableAudio();
  }

  setDark(id: string, on: boolean) {
    this.patch(id, { dark: on });
    this.savePrefsOf(id);
    this.sessions.get(id)?.player?.setScreenPower(!on);
  }

  action(id: string, name: DeviceAction) {
    this.sessions.get(id)?.player?.action(name);
  }

  // ---------------------------------------------------------------- pop-out windows

  /** Moves the session out of the page into its own window. */
  async popOut(id: string, info: DeviceInfo) {
    const host = this.popouts;
    if (!host) return;
    const route = this.sessions.get(id)?.route ?? "full";
    if (host.native) {
      // Hand the stream over: the window joins it, and this window stops decoding it.
      this.close(id, true);
      this.patch(id, { popped: true });
      try {
        await host.open(id, info);
      } catch (err) {
        this.patch(id, { popped: false });
        throw err;
      }
    } else {
      this.open(id, info, route);
      this.patch(id, { popped: true });
      await host.open(id, info);
    }
  }

  bringForward(id: string) {
    void this.popouts?.focus(id);
  }

  /** Closes its window; the session stops. */
  async closePopout(id: string) {
    if (!this.popouts) return;
    await this.popouts.close(id);
    if (!this.popouts.native) {
      this.close(id);
      this.patch(id, { popped: false, held: true });
    }
  }
}
