// ScreenPlayer: one live device screen on one canvas. Connects to the shell's WebSocket, decodes
// with WebCodecs, draws the newest frame on each animation frame, sends input, and reports
// status and statistics. Framework-free; several can run at once (one per canvas).

import { H264Decoder, webCodecsAvailable, type Acceleration, type Bitstream, type FrameMeta } from "./decoder";
import { fitRect, type Fit } from "./geometry";
import { AudioOut, type AudioStats } from "./audio";
import { InputController } from "./input";
import { Kind, nowUnixMs, parseFrame, type DeviceAction, type InputMessage, type InputMode, type ServerMessage, type StreamView } from "./wire";

export type PlayerState =
  /** Opening the socket. */
  | "connecting"
  /** Connected, waiting for the first picture. */
  | "waiting"
  | "playing"
  /** The socket dropped; trying again. */
  | "reconnecting"
  /** The stream ended (see `message`). */
  | "ended"
  /** This web view cannot decode the stream, or the connection was refused. */
  | "error";

export type PlayerStatus = {
  state: PlayerState;
  message: string | null;
  /** Video frame size (changes on rotation). */
  width: number;
  height: number;
  inputMode: InputMode;
  screenOn: boolean;
  /** The device's own screen is on (true), off and sending nothing (false), or not known (null).
   * Show "screen off" over the last picture when false. */
  deviceAwake: boolean | null;
  deviceName: string | null;
  /** True while the pointer is captured in mouse mode (Escape releases it). */
  pointerLocked: boolean;
  stream: StreamView | null;
};

export type Summary = { avg: number; p95: number; max: number };

export type PlayerStats = {
  width: number;
  height: number;
  codec: string | null;
  acceleration: Acceleration;
  /** Per second over the last window. */
  receivedFps: number;
  decodedFps: number;
  drawnFps: number;
  kbps: number;
  /** From handing a frame to the decoder until it came out. */
  decodeMs: Summary;
  /** From the shell reading a packet off the device socket until the page received it. */
  shellToPageMs: Summary;
  /** From the shell reading a packet until it was drawn: everything on this computer. */
  pcLatencyMs: Summary;
  /** Spread of arrival time against the device's own timestamps (network and encoder jitter). */
  arrivalJitterMs: number;
  /** Round trip page to shell and back (ping). */
  rttMs: number | null;
  framesDecoded: number;
  framesDrawn: number;
  /** Frames not decoded (decoder behind, waiting for a key frame) or decoded but replaced before
   * they could be drawn. */
  dropped: number;
  replacedBeforeDraw: number;
  decodeErrors: number;
  keyFrames: number;
  decodeQueue: number;
  /** Sound, when the stream has it and the player plays it. */
  audio: AudioStats | null;
};

export type ScreenPlayerOptions = {
  canvas: HTMLCanvasElement;
  /** From `screen_live_start`. */
  url: string;
  /** Accept input (false for thumbnails). Default true. */
  interactive?: boolean;
  /** "contain" (default) letterboxes; "cover" fills and crops. */
  fit?: Fit;
  /** Canvas pixels per CSS pixel. Default: devicePixelRatio. Thumbnails may pass 1. */
  pixelRatio?: number;
  /** Background behind the letterbox (a CSS colour); default transparent. */
  background?: string;
  acceleration?: Acceleration;
  bitstream?: Bitstream;
  /** Frames allowed to queue in the decoder before frames are dropped until a key frame. */
  maxDecodeQueue?: number;
  statsIntervalMs?: number;
  /** Play the device's sound when the stream carries it (start the stream with `audio: true`).
   * Call `enableAudio()` from a click if the web view requires a gesture. Default false. */
  audio?: boolean;
  /** Reconnect attempts after an unexpected close. Default 3. */
  reconnects?: number;
  onStatus?: (s: PlayerStatus) => void;
  onStats?: (s: PlayerStats) => void;
  /** The device clipboard changed (only when the session was started with autosync). */
  onClipboard?: (text: string) => void;
  /** After each frame is drawn: when it was read off the device socket, received, decoded, drawn. */
  onFrame?: (f: DrawnFrame) => void;
};

export type DrawnFrame = {
  seq: number;
  ptsUs: number;
  width: number;
  height: number;
  shellReceivedMs: number;
  pageReceivedMs: number;
  decodeStartMs: number;
  drawnMs: number;
};

class Window1s {
  private samples: { t: number; v: number }[] = [];
  push(v: number, t = performance.now()) {
    this.samples.push({ t, v });
  }
  take(windowMs: number): number[] {
    const cut = performance.now() - windowMs;
    this.samples = this.samples.filter((s) => s.t >= cut);
    return this.samples.map((s) => s.v);
  }
}

function summarise(v: number[]): Summary {
  if (v.length === 0) return { avg: 0, p95: 0, max: 0 };
  const s = [...v].sort((a, b) => a - b);
  const avg = s.reduce((a, b) => a + b, 0) / s.length;
  const p95 = s[Math.min(s.length - 1, Math.floor(s.length * 0.95))] ?? 0;
  return { avg, p95, max: s[s.length - 1] ?? 0 };
}

export class ScreenPlayer {
  private readonly opts: Required<Omit<ScreenPlayerOptions, "onStatus" | "onStats" | "onClipboard" | "onFrame" | "background">> &
    Pick<ScreenPlayerOptions, "onStatus" | "onStats" | "onClipboard" | "onFrame" | "background">;
  private readonly canvas: HTMLCanvasElement;
  private readonly ctx: CanvasRenderingContext2D;
  private ws: WebSocket | null = null;
  private decoder: H264Decoder | null = null;
  private input: InputController | null = null;
  private audioOut: AudioOut | null = null;
  private latest: { frame: VideoFrame; meta: FrameMeta } | null = null;
  private raf = 0;
  private resizeObserver: ResizeObserver | null = null;
  private statsTimer = 0;
  private pingTimer = 0;
  private destroyed = false;
  private reconnectsLeft: number;
  private nextRequest = 1;
  private readonly pending = new Map<number, { resolve: (v: string) => void; reject: (e: Error) => void }>();
  private _status: PlayerStatus;
  private counters = { decoded: 0, drawn: 0, keyFrames: 0, replaced: 0 };
  private readonly win = {
    received: new Window1s(),
    bytes: new Window1s(),
    decoded: new Window1s(),
    drawn: new Window1s(),
    decodeMs: new Window1s(),
    shellToPage: new Window1s(),
    pcLatency: new Window1s(),
    offset: new Window1s(),
  };
  private rtt: number | null = null;
  private pendingAudioConfig: Uint8Array | null = null;
  private audioConfigured = false;
  private lastStats: PlayerStats | null = null;

  constructor(options: ScreenPlayerOptions) {
    this.opts = {
      interactive: true,
      fit: "contain",
      pixelRatio: 0,
      acceleration: "prefer-hardware",
      bitstream: "avc",
      maxDecodeQueue: 6,
      statsIntervalMs: 1000,
      reconnects: 3,
      audio: false,
      ...options,
    };
    this.canvas = options.canvas;
    const ctx = this.canvas.getContext("2d", { alpha: true, desynchronized: true });
    if (!ctx) throw new Error("The canvas has no 2D context.");
    this.ctx = ctx;
    this.reconnectsLeft = this.opts.reconnects;
    this._status = { state: "connecting", message: null, width: 0, height: 0, inputMode: "touch", screenOn: true, deviceAwake: null, deviceName: null, pointerLocked: false, stream: null };
  }

  get status(): PlayerStatus {
    return this._status;
  }

  get stats(): PlayerStats | null {
    return this.lastStats;
  }

  /** Connects and starts playing. */
  start() {
    if (!webCodecsAvailable()) {
      this.setStatus({ state: "error", message: "This web view cannot decode video (no WebCodecs)." });
      return;
    }
    this.resizeObserver = new ResizeObserver(() => this.resizeCanvas());
    this.resizeObserver.observe(this.canvas);
    this.resizeCanvas();
    if (this.opts.interactive) {
      this.input = new InputController(this.canvas, {
        send: (m) => this.send(m),
        frameSize: () => ({ width: this._status.width, height: this._status.height }),
        fit: () => this.opts.fit,
        mode: () => this._status.inputMode,
        onPointerLock: (locked) => this.setStatus({ pointerLocked: locked }),
      });
    }
    this.statsTimer = window.setInterval(() => this.emitStats(), this.opts.statsIntervalMs);
    this.pingTimer = window.setInterval(() => this.send({ t: "ping", c: nowUnixMs() }), 2000);
    this.connect();
  }

  /** Stops playing and releases everything. The stream itself keeps running in the shell until
   * `screen_live_stop` or until nobody has watched it for a while. */
  destroy() {
    if (this.destroyed) return;
    this.destroyed = true;
    window.clearInterval(this.statsTimer);
    window.clearInterval(this.pingTimer);
    if (this.raf) cancelAnimationFrame(this.raf);
    this.resizeObserver?.disconnect();
    this.input?.destroy();
    this.ws?.close();
    this.ws = null;
    this.decoder?.close();
    this.audioOut?.close();
    this.audioOut = null;
    this.latest?.frame.close();
    this.latest = null;
    for (const p of this.pending.values()) p.reject(new Error("The player was closed."));
    this.pending.clear();
  }

  // ---------------------------------------------------------------- commands

  /** Starts playing the device's sound (the stream must have been started with `audio: true`).
   * Resolves with the audio context's state ("running" when it plays). */
  async enableAudio(): Promise<string> {
    const codec = this._status.stream?.audio_codec;
    if (!codec) return "no-audio";
    if (!this.audioOut) this.audioOut = new AudioOut(codec, { targetLatencyS: 0.06, maxLatencyS: 0.25, onError: (m) => this.setStatus({ message: m }) });
    return this.audioOut.enable();
  }

  setVolume(v: number) {
    this.audioOut?.setVolume(v);
  }

  setInputMode(mode: InputMode) {
    this.send({ t: "mode", mode });
  }

  action(name: DeviceAction) {
    this.send({ t: "action", name });
  }

  /** Turns the device's own display off or on; the stream keeps going. */
  setScreenPower(on: boolean) {
    this.send({ t: "screen_power", on });
  }

  text(s: string) {
    this.send({ t: "text", s });
  }

  /** Sends raw input (see `InputMessage`). */
  send(m: InputMessage) {
    if (this.ws?.readyState === WebSocket.OPEN) this.ws.send(JSON.stringify(m));
  }

  setClipboard(text: string, paste = false): Promise<void> {
    return this.request((id) => ({ t: "clipboard_set", id, text, paste })).then(() => undefined);
  }

  getClipboard(copy: "none" | "copy" | "cut" = "none"): Promise<string> {
    return this.request((id) => ({ t: "clipboard_get", id, copy }));
  }

  private request(make: (id: number) => InputMessage): Promise<string> {
    const id = this.nextRequest++;
    return new Promise((resolve, reject) => {
      if (this.ws?.readyState !== WebSocket.OPEN) {
        reject(new Error("Not connected."));
        return;
      }
      this.pending.set(id, { resolve, reject });
      this.send(make(id));
      window.setTimeout(() => {
        if (this.pending.delete(id)) reject(new Error("The device did not answer."));
      }, 4000);
    });
  }

  // ---------------------------------------------------------------- connection

  private connect() {
    if (this.destroyed) return;
    const ws = new WebSocket(this.opts.url);
    ws.binaryType = "arraybuffer";
    this.ws = ws;
    this.audioConfigured = false;
    this.decoder?.close();
    this.decoder = new H264Decoder(
      {
        frame: (frame, meta, decodeMs) => this.onFrame(frame, meta, decodeMs),
        needKeyFrame: () => this.send({ t: "action", name: "key_frame" }),
        error: (message) => this.setStatus({ message: `Decoder: ${message}` }),
        configured: () => {},
      },
      { acceleration: this.opts.acceleration, bitstream: this.opts.bitstream, maxQueue: this.opts.maxDecodeQueue },
    );
    let ended = false;
    let opened = false;
    ws.onopen = () => {
      opened = true;
      this.reconnectsLeft = this.opts.reconnects;
      this.setStatus({ state: "waiting", message: null });
    };
    ws.onmessage = (ev) => {
      if (typeof ev.data === "string") {
        const m = JSON.parse(ev.data) as ServerMessage;
        if (m.type === "ended") ended = true;
        this.onText(m);
      } else {
        this.onBinary(ev.data as ArrayBuffer);
      }
    };
    ws.onclose = (ev) => {
      if (this.destroyed || this.ws !== ws) return;
      if (ended || this._status.state === "ended" || this._status.state === "error") return;
      // Refused at the handshake (wrong token or origin): no point retrying.
      if (!opened && ev.code === 1006 && this.reconnectsLeft === this.opts.reconnects) {
        this.setStatus({ state: "error", message: "The screen stream refused the connection." });
        return;
      }
      if (this.reconnectsLeft > 0) {
        this.reconnectsLeft--;
        this.setStatus({ state: "reconnecting", message: "Connection lost; reconnecting." });
        window.setTimeout(() => this.connect(), 500);
      } else {
        this.setStatus({ state: "error", message: "The connection to the screen stream was lost." });
      }
    };
  }

  private onText(m: ServerMessage) {
    switch (m.type) {
      case "hello":
      case "status": {
        const s = m.stream;
        this.setStatus({ stream: s, deviceName: s.device_name, inputMode: s.input_mode, screenOn: s.screen_on, deviceAwake: s.device_awake });
        if (s.input_mode !== this._status.inputMode) this.input?.modeChanged();
        if (s.phase === "ended") this.setStatus({ state: "ended", message: s.end_message });
        if (this.opts.audio && s.audio_codec && !this.audioOut) void this.enableAudio();
        break;
      }
      case "ended":
        this.setStatus({ state: "ended", message: m.message });
        break;
      case "clipboard":
        this.opts.onClipboard?.(m.text);
        break;
      case "clipboard_get":
      case "clipboard_set": {
        const p = this.pending.get(m.id);
        if (!p) break;
        this.pending.delete(m.id);
        if (m.ok) p.resolve(m.type === "clipboard_get" ? (m.text ?? "") : "");
        else p.reject(new Error(m.error ?? "failed"));
        break;
      }
      case "pong":
        this.rtt = nowUnixMs() - m.c;
        break;
      case "error":
        if (this._status.state === "connecting" || this._status.state === "waiting") this.setStatus({ state: "error", message: m.message });
        else this.setStatus({ message: m.message });
        break;
    }
  }

  private onBinary(buf: ArrayBuffer) {
    const received = nowUnixMs();
    const f = parseFrame(buf);
    if (!f || !this.decoder) return;
    if (f.kind === Kind.Session) {
      if (f.width !== this._status.width || f.height !== this._status.height) {
        this.setStatus({ width: f.width, height: f.height });
        this.input?.releaseAll();
      }
      return;
    }
    if (f.kind === Kind.Config) {
      this.decoder.config(f.data);
      return;
    }
    if (f.kind === Kind.AudioConfig) {
      this.pendingAudioConfig = f.data.slice();
      this.audioOut?.configure(this.pendingAudioConfig);
      this.audioConfigured = !!this.audioOut;
      return;
    }
    if (f.kind === Kind.Audio) {
      if (this.audioOut && this.pendingAudioConfig && !this.audioConfigured) {
        this.audioOut.configure(this.pendingAudioConfig);
        this.audioConfigured = true;
      }
      this.audioOut?.push(f.ptsUs, f.data);
      return;
    }
    this.win.received.push(1);
    this.win.bytes.push(buf.byteLength);
    this.win.shellToPage.push(received - f.shellReceivedMs);
    this.win.offset.push(received - f.ptsUs / 1000);
    const key = f.kind === Kind.Key;
    if (key) this.counters.keyFrames++;
    this.decoder.decode(key, { seq: f.seq, ptsUs: f.ptsUs, shellReceivedMs: f.shellReceivedMs, shellSentMs: f.shellSentMs, pageReceivedMs: received, decodeStartMs: 0 }, f.data);
  }

  private onFrame(frame: VideoFrame, meta: FrameMeta, decodeMs: number) {
    this.counters.decoded++;
    this.win.decoded.push(1);
    this.win.decodeMs.push(decodeMs);
    if (this.latest) {
      this.latest.frame.close();
      this.counters.replaced++;
    }
    this.latest = { frame, meta };
    if (this._status.state !== "playing") this.setStatus({ state: "playing", message: null });
    if (!this.raf) this.raf = requestAnimationFrame(() => this.draw());
  }

  // ---------------------------------------------------------------- drawing

  private resizeCanvas() {
    const ratio = this.opts.pixelRatio || window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(this.canvas.clientWidth * ratio));
    const h = Math.max(1, Math.round(this.canvas.clientHeight * ratio));
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w;
      this.canvas.height = h;
    }
  }

  private draw() {
    this.raf = 0;
    const l = this.latest;
    if (!l || this.destroyed) return;
    this.latest = null;
    const { frame, meta } = l;
    const fw = frame.displayWidth;
    const fh = frame.displayHeight;
    const cw = this.canvas.width;
    const ch = this.canvas.height;
    const r = fitRect(cw, ch, fw, fh, this.opts.fit);
    const ctx = this.ctx;
    if (this.opts.background) {
      ctx.fillStyle = this.opts.background;
      ctx.fillRect(0, 0, cw, ch);
    } else {
      ctx.clearRect(0, 0, cw, ch);
    }
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = r.w < fw * 0.6 ? "high" : "low";
    ctx.drawImage(frame, r.x, r.y, r.w, r.h);
    frame.close();
    const now = nowUnixMs();
    this.counters.drawn++;
    this.win.drawn.push(1);
    this.win.pcLatency.push(now - meta.shellReceivedMs);
    this.opts.onFrame?.({
      seq: meta.seq,
      ptsUs: meta.ptsUs,
      width: fw,
      height: fh,
      shellReceivedMs: meta.shellReceivedMs,
      pageReceivedMs: meta.pageReceivedMs,
      decodeStartMs: meta.decodeStartMs,
      drawnMs: now,
    });
  }

  // ---------------------------------------------------------------- status and stats

  private setStatus(p: Partial<PlayerStatus>) {
    const next = { ...this._status, ...p };
    const changed = (Object.keys(p) as (keyof PlayerStatus)[]).some((k) => this._status[k] !== next[k]);
    if (!changed) return;
    this._status = next;
    this.opts.onStatus?.(next);
  }

  private emitStats() {
    const ms = this.opts.statsIntervalMs;
    const per = 1000 / ms;
    const offsets = this.win.offset.take(ms);
    const jitter = offsets.length > 1 ? Math.max(...offsets) - Math.min(...offsets) : 0;
    const s: PlayerStats = {
      width: this._status.width,
      height: this._status.height,
      codec: this.decoder?.codec ?? null,
      acceleration: this.decoder?.currentAcceleration ?? this.opts.acceleration,
      receivedFps: this.win.received.take(ms).length * per,
      decodedFps: this.win.decoded.take(ms).length * per,
      drawnFps: this.win.drawn.take(ms).length * per,
      kbps: (this.win.bytes.take(ms).reduce((a, b) => a + b, 0) * 8 * per) / 1000,
      decodeMs: summarise(this.win.decodeMs.take(ms)),
      shellToPageMs: summarise(this.win.shellToPage.take(ms)),
      pcLatencyMs: summarise(this.win.pcLatency.take(ms)),
      arrivalJitterMs: jitter,
      rttMs: this.rtt,
      framesDecoded: this.counters.decoded,
      framesDrawn: this.counters.drawn,
      dropped: this.decoder?.dropped ?? 0,
      replacedBeforeDraw: this.counters.replaced,
      decodeErrors: this.decoder?.decodeErrors ?? 0,
      keyFrames: this.counters.keyFrames,
      decodeQueue: this.decoder?.queueSize ?? 0,
      audio: this.audioOut?.getStats() ?? null,
    };
    this.lastStats = s;
    this.opts.onStats?.(s);
  }
}
