// The live-screen wire format between the desktop shell (src-tauri/src/screen/live.rs) and the
// player. Binary frames from the shell carry video; text frames carry JSON both ways.
//
// Binary frame, little-endian, 32-byte header:
//   0       u8   kind: 1 session (size), 2 configuration, 3 key frame, 4 frame,
//                5 audio configuration (OpusHead), 6 audio packet
//   4..8    u32  packet sequence number (session: width)
//   8..16   f64  presentation time in µs (session: u32 height, u32 flags)
//   16..24  f64  when the shell read it from the device socket, Unix ms
//   24..32  f64  when the shell queued it for this socket, Unix ms
//   32..         payload (H.264 Annex B)

export const HEADER_SIZE = 32;

export const Kind = {
  Session: 1,
  Config: 2,
  Key: 3,
  Frame: 4,
  AudioConfig: 5,
  Audio: 6,
} as const;

export type SessionFrame = {
  kind: typeof Kind.Session;
  width: number;
  height: number;
  clientResized: boolean;
  shellReceivedMs: number;
};

export type PacketFrame = {
  kind: typeof Kind.Config | typeof Kind.Key | typeof Kind.Frame | typeof Kind.AudioConfig | typeof Kind.Audio;
  seq: number;
  ptsUs: number;
  shellReceivedMs: number;
  shellSentMs: number;
  data: Uint8Array;
};

export type WireFrame = SessionFrame | PacketFrame;

export function parseFrame(buf: ArrayBuffer): WireFrame | null {
  if (buf.byteLength < HEADER_SIZE) return null;
  const v = new DataView(buf);
  const kind = v.getUint8(0);
  if (kind === Kind.Session) {
    return {
      kind,
      width: v.getUint32(4, true),
      height: v.getUint32(8, true),
      clientResized: v.getUint32(12, true) !== 0,
      shellReceivedMs: v.getFloat64(16, true),
    };
  }
  if (kind === Kind.Config || kind === Kind.Key || kind === Kind.Frame || kind === Kind.AudioConfig || kind === Kind.Audio) {
    return {
      kind,
      seq: v.getUint32(4, true),
      ptsUs: v.getFloat64(8, true),
      shellReceivedMs: v.getFloat64(16, true),
      shellSentMs: v.getFloat64(24, true),
      data: new Uint8Array(buf, HEADER_SIZE),
    };
  }
  return null;
}

/** Builds a binary frame as the shell does (tests and the lab's synthetic source use it). */
export function encodeFrame(f: WireFrame): ArrayBuffer {
  const payload = f.kind === Kind.Session ? new Uint8Array(0) : f.data;
  const buf = new ArrayBuffer(HEADER_SIZE + payload.byteLength);
  const v = new DataView(buf);
  v.setUint8(0, f.kind);
  if (f.kind === Kind.Session) {
    v.setUint32(4, f.width, true);
    v.setUint32(8, f.height, true);
    v.setUint32(12, f.clientResized ? 1 : 0, true);
    v.setFloat64(16, f.shellReceivedMs, true);
  } else {
    v.setUint32(4, f.seq, true);
    v.setFloat64(8, f.ptsUs, true);
    v.setFloat64(16, f.shellReceivedMs, true);
    v.setFloat64(24, f.shellSentMs, true);
    new Uint8Array(buf, HEADER_SIZE).set(payload);
  }
  return buf;
}

export type InputMode = "touch" | "mouse";
export type StreamPhase = "starting" | "ready" | "stopping" | "ended";

/** What the shell says about a stream (`LiveView` in live.rs). */
export type StreamView = {
  stream_id: string;
  device_id: string;
  profile: "full" | "preview";
  phase: StreamPhase;
  width: number;
  height: number;
  input_mode: InputMode;
  screen_on: boolean;
  /** The device's own screen: on, off (asleep: no frames come), or null when not known yet. */
  device_awake: boolean | null;
  device_name: string | null;
  viewers: number;
  end_reason: string | null;
  end_message: string | null;
  millis_to_first_frame: number | null;
  /** The stream's sound codec, or null without sound. */
  audio_codec: "opus" | "aac" | "flac" | "raw" | null;
};

export type ServerMessage =
  | { type: "hello"; stream: StreamView; server_time: number }
  | { type: "status"; stream: StreamView }
  | { type: "ended"; reason: string; message: string }
  | { type: "clipboard"; text: string }
  | { type: "clipboard_get"; id: number; ok: boolean; text?: string; error?: string }
  | { type: "clipboard_set"; id: number; ok: boolean; error?: string | null }
  | { type: "pong"; c: number; s: number }
  | { type: "error"; message: string };

export type TouchPhase = "down" | "move" | "up" | "cancel";

export type DeviceAction =
  | "back"
  | "home"
  | "app_switch"
  | "power"
  | "volume_up"
  | "volume_down"
  | "menu"
  | "rotate"
  | "notifications"
  | "settings"
  | "collapse"
  | "key_frame";

/** Input messages to the shell (`Input` in live.rs). Positions are video-frame pixels. */
export type InputMessage =
  | { t: "touch"; a: TouchPhase; id: number; x: number; y: number; w: number; h: number; p?: number }
  | { t: "scroll"; x: number; y: number; w: number; h: number; hs: number; vs: number }
  | { t: "key"; a: "down" | "up"; code: number; repeat?: number; meta?: number }
  | { t: "text"; s: string }
  | { t: "hid_mouse"; b: number; dx: number; dy: number }
  | { t: "hid_scroll"; b: number; hs: number; vs: number }
  | { t: "hid_keys"; m: number; k: number[] }
  | { t: "action"; name: DeviceAction }
  | { t: "screen_power"; on: boolean }
  | { t: "mode"; mode: InputMode }
  | { t: "clipboard_set"; id: number; text: string; paste?: boolean }
  | { t: "clipboard_get"; id: number; copy?: "none" | "copy" | "cut" }
  | { t: "ping"; c: number };

/** Wall-clock milliseconds with sub-millisecond resolution (same clock as the shell's stamps). */
export function nowUnixMs(): number {
  return performance.timeOrigin + performance.now();
}
