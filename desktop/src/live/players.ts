/**
 * What a live session plays through: the real player (the shell's stream, decoded by WebCodecs) or, with the
 * mock backend, a simulated screen drawn on the same kind of canvas, so every state of the device page can
 * be seen without a device.
 */
import type { HubApi, ScreenSession } from "../api/contract";
import { ScreenPlayer, startLiveScreen, stopLiveScreen, type DeviceAction, type InputMode, type PlayerStatus } from "../screen-player";
import { MockScreenPlayer } from "./mockScreen";

export type SourceStatus = Pick<PlayerStatus, "state" | "message" | "width" | "height" | "deviceAwake" | "pointerLocked" | "inputMode">;

export interface PlayerHandle {
  setInputMode(mode: InputMode): void;
  action(name: DeviceAction): void;
  setScreenPower(on: boolean): void;
  enableAudio(): Promise<string>;
  destroy(): void;
}

export interface StartOptions {
  mode: InputMode;
  sound: boolean;
  dark: boolean;
  /** The kind of device, for the mock's drawing. */
  kind: "phone" | "tablet" | "laptop" | "desktop";
  name: string;
}

export interface StartedStream {
  streamId: string;
  player: PlayerHandle;
  /** The route the stream turned out to be on (a pop-out joining a basic view stream learns it here). */
  route?: "full" | "basic";
}

export interface LiveSource {
  readonly kind: "real" | "mock";
  start(deviceId: string, canvas: HTMLCanvasElement, opts: StartOptions, onStatus: (s: SourceStatus) => void): Promise<StartedStream>;
  stop(streamId: string): Promise<void>;
}

/** Thrown when a stream cannot start: the shell's `{ kind, message }`. */
export class LiveStartError extends Error {
  constructor(
    message: string,
    readonly kind: string,
  ) {
    super(message);
  }
}

function startError(err: unknown): LiveStartError {
  if (err && typeof err === "object" && "message" in err) {
    const e = err as { kind?: unknown; message?: unknown };
    return new LiveStartError(String(e.message), typeof e.kind === "string" ? e.kind : "failed");
  }
  return new LiveStartError(typeof err === "string" ? err : "The screen did not start.", "failed");
}

/** Debug builds: a fake device's adb server port (`axihub-fake-device`, see the developer panel), kept in
 * this web view's storage as `{ serial: port }`. Release builds of the shell ignore it. */
export const FAKE_ADB_KEY = "axihub.debug.fakeAdb";

export function fakeAdbPort(deviceId: string): number | undefined {
  if (!deviceId.startsWith("adb:")) return undefined;
  try {
    const map = JSON.parse(localStorage.getItem(FAKE_ADB_KEY) ?? "{}") as Record<string, unknown>;
    const port = map[deviceId.slice(4)];
    return typeof port === "number" ? port : undefined;
  } catch {
    return undefined;
  }
}

export const realSource: LiveSource = {
  kind: "real",
  async start(deviceId, canvas, opts, onStatus) {
    let started;
    try {
      started = await startLiveScreen(deviceId, "full", { input_mode: opts.mode, audio: opts.sound, turn_screen_off: opts.dark, debug_adb_port: fakeAdbPort(deviceId) });
    } catch (err) {
      throw startError(err);
    }
    const player = new ScreenPlayer({ canvas, url: started.url, audio: opts.sound, background: "#000", onStatus });
    player.start();
    // A pop-out window joining a device shown without debugging gets its basic view stream.
    if (started.stream.stream_id.startsWith("basic.")) return { streamId: started.stream.stream_id, player: touchOnly(player), route: "basic" };
    return { streamId: started.stream.stream_id, player };
  },
  async stop(streamId) {
    await stopLiveScreen(streamId).catch(() => {});
  },
};

/**
 * Basic view (the screen without debugging): the core's screen session, asked for on the device, delivered
 * to the same player through the shell's live-screen socket (`basic.<device>` streams, src-tauri/src/screen/
 * basic.rs). Touch only: the pointer mode and the device's screen power belong to full control. `onSession`
 * gets the session as the command returns it (its changes arrive as `screen_session_changed`).
 */
export function basicSource(api: HubApi, onSession: (s: ScreenSession) => void): LiveSource {
  if (api.kind === "mock") return mockBasicSource(api, onSession);
  return {
    kind: "real",
    async start(deviceId, canvas, opts, onStatus) {
      let started;
      try {
        started = await api.screen_session_start(deviceId, opts.sound);
      } catch (err) {
        throw startError(err);
      }
      onSession(started.session);
      const player = new ScreenPlayer({ canvas, url: started.url, audio: opts.sound, background: "#000", onStatus, reconnects: 3 });
      player.start();
      return { streamId: started.stream_id, player: touchOnly(player) };
    },
    async stop(streamId) {
      await stopLiveScreen(streamId).catch(() => {});
    },
  };
}

/** A player without the full-control parts (mouse mode, the device's screen power). */
function touchOnly(p: PlayerHandle): PlayerHandle {
  return {
    setInputMode: () => {},
    action: (name) => p.action(name),
    setScreenPower: () => {},
    enableAudio: () => p.enableAudio(),
    destroy: () => p.destroy(),
  };
}

/** The mock: the simulated phone asks its user (mock/phase3.ts), then its synthetic screen plays. */
function mockBasicSource(api: HubApi, onSession: (s: ScreenSession) => void): LiveSource {
  const players = new Map<string, { player: MockScreenPlayer | null; off: () => void }>();
  return {
    kind: "mock",
    async start(deviceId, canvas, opts, onStatus) {
      let started;
      try {
        started = await api.screen_session_start(deviceId, opts.sound);
      } catch (err) {
        throw startError(err);
      }
      onSession(started.session);
      onStatus({ state: "waiting", message: null, width: 0, height: 0, deviceAwake: true, pointerLocked: false, inputMode: "touch" });
      const entry: { player: MockScreenPlayer | null; off: () => void } = { player: null, off: () => {} };
      players.set(started.stream_id, entry);
      const begin = () => {
        if (entry.player) return;
        entry.player = new MockScreenPlayer({ canvas, kind: opts.kind === "tablet" ? "tablet" : "phone", name: opts.name, mode: "touch", onStatus });
        entry.player.start();
      };
      void api
        .on("screen_session_changed", (s) => {
          if (s.id !== started.session.id) return;
          if (s.state === "live") begin();
          if (s.state === "ended") onStatus({ state: "ended", message: s.error ?? "The screen stopped.", width: 0, height: 0, deviceAwake: true, pointerLocked: false, inputMode: "touch" });
        })
        .then((off) => (entry.off = off));
      const handle: PlayerHandle = {
        setInputMode: () => {},
        action: (name) => entry.player?.action(name),
        setScreenPower: () => {},
        enableAudio: async () => "",
        destroy: () => {
          entry.off();
          entry.player?.destroy();
        },
      };
      return { streamId: started.stream_id, player: handle };
    },
    async stop(streamId) {
      const e = players.get(streamId);
      players.delete(streamId);
      e?.player?.destroy();
      e?.off();
      const sessions = await api.list_screen_sessions().catch(() => [] as ScreenSession[]);
      for (const s of sessions) if (`basic.${s.peer}` === streamId) await api.screen_session_stop(s.id).catch(() => {});
    },
  };
}

/** Simulated streams, for the mock backend. Review hooks can make the next start fail or a stream drop. */
export const mockSource: LiveSource & { failNext: string | null; players: Map<string, MockScreenPlayer> } = {
  kind: "mock",
  failNext: null,
  players: new Map(),
  async start(deviceId, canvas, opts, onStatus) {
    if (this.failNext) {
      const kind = this.failNext;
      this.failNext = null;
      throw new LiveStartError("The device did not answer.", kind);
    }
    const id = `mock-${deviceId}`;
    const existing = this.players.get(id);
    if (existing) existing.destroy();
    const player = new MockScreenPlayer({ canvas, kind: opts.kind === "tablet" ? "tablet" : "phone", name: opts.name, mode: opts.mode, onStatus });
    this.players.set(id, player);
    player.start();
    return { streamId: id, player };
  },
  async stop(streamId) {
    this.players.get(streamId)?.destroy();
    this.players.delete(streamId);
  },
};
