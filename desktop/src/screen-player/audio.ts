// The device's sound: Opus decoded with WebCodecs' AudioDecoder (or raw 16-bit PCM), played
// through Web Audio with a small buffer. Each decoded block is scheduled right after the previous
// one; when playback falls more than `maxLatencyS` behind (a stall, a hidden window), the backlog
// is dropped and playback restarts `targetLatencyS` ahead, so sound never drifts away from the
// picture.

export type AudioCodecName = "opus" | "aac" | "flac" | "raw";

export type AudioStats = {
  packets: number;
  decoded: number;
  /** Times the buffer ran dry (playback had to restart). */
  underruns: number;
  /** Times the backlog was dropped to catch up. */
  catchUps: number;
  decodeErrors: number;
  /** Sound buffered ahead of the speaker, ms. */
  bufferedMs: number;
  state: AudioContextState | "off";
};

const SAMPLE_RATE = 48000;
const CHANNELS = 2;

export function audioDecodingAvailable(): boolean {
  return typeof globalThis.AudioDecoder === "function" && typeof globalThis.EncodedAudioChunk === "function";
}

export class AudioOut {
  private ctx: AudioContext | null = null;
  private decoder: AudioDecoder | null = null;
  private playhead = 0;
  private gain: GainNode | null = null;
  private readonly stats: AudioStats = { packets: 0, decoded: 0, underruns: 0, catchUps: 0, decodeErrors: 0, bufferedMs: 0, state: "off" };
  private config: Uint8Array | null = null;
  /** Blocks scheduled and not yet finished (stopped when the backlog is dropped). */
  private readonly sources = new Set<AudioBufferSourceNode>();
  private closed = false;

  constructor(
    private readonly codec: AudioCodecName,
    private readonly opts: { targetLatencyS: number; maxLatencyS: number; onError?: (m: string) => void } = { targetLatencyS: 0.06, maxLatencyS: 0.25 },
  ) {}

  /** Starts (or resumes) the audio context. Browsers allow this from a user gesture; WebView2 in
   * Tauri also allows it at any time. Returns the context state. */
  async enable(): Promise<AudioContextState> {
    if (!this.ctx) {
      this.ctx = new AudioContext({ sampleRate: SAMPLE_RATE, latencyHint: "interactive" });
      this.gain = this.ctx.createGain();
      this.gain.connect(this.ctx.destination);
    }
    if (this.ctx.state === "suspended") await this.ctx.resume().catch(() => {});
    this.stats.state = this.ctx.state;
    return this.ctx.state;
  }

  setVolume(v: number) {
    if (this.gain) this.gain.gain.value = Math.max(0, Math.min(1, v));
  }

  /** The codec's configuration packet (OpusHead for Opus). */
  configure(data: Uint8Array) {
    this.config = data.slice();
    if (this.codec !== "opus" && this.codec !== "aac" && this.codec !== "flac") return;
    if (!audioDecodingAvailable()) {
      this.opts.onError?.("This web view cannot decode audio (no WebCodecs AudioDecoder).");
      return;
    }
    try {
      this.decoder?.close();
    } catch {
      // closed already
    }
    this.decoder = new AudioDecoder({
      output: (d) => this.play(d),
      error: (e) => {
        this.stats.decodeErrors++;
        this.opts.onError?.(`audio decoder: ${e.message}`);
      },
    });
    const codec = this.codec === "aac" ? "mp4a.40.2" : this.codec;
    this.decoder.configure({ codec, sampleRate: SAMPLE_RATE, numberOfChannels: CHANNELS, description: this.config });
  }

  /** One encoded packet. */
  push(ptsUs: number, data: Uint8Array) {
    if (this.closed) return;
    this.stats.packets++;
    if (this.codec === "raw") {
      this.playPcm(data);
      return;
    }
    if (!this.decoder || this.decoder.state !== "configured") return;
    try {
      this.decoder.decode(new EncodedAudioChunk({ type: "key", timestamp: ptsUs, data }));
    } catch (e) {
      this.stats.decodeErrors++;
      this.opts.onError?.(`audio decode: ${String(e)}`);
    }
  }

  private play(d: AudioData) {
    this.stats.decoded++;
    const ctx = this.ctx;
    if (!ctx || ctx.state !== "running") {
      d.close();
      return;
    }
    const frames = d.numberOfFrames;
    const channels = Math.min(d.numberOfChannels, CHANNELS);
    const buf = ctx.createBuffer(CHANNELS, frames, d.sampleRate);
    for (let c = 0; c < CHANNELS; c++) {
      const plane = new Float32Array(frames);
      d.copyTo(plane, { planeIndex: Math.min(c, channels - 1), format: "f32-planar" });
      buf.copyToChannel(plane, c);
    }
    d.close();
    this.schedule(buf);
  }

  private playPcm(data: Uint8Array) {
    const ctx = this.ctx;
    if (!ctx || ctx.state !== "running") return;
    const frames = Math.floor(data.byteLength / (2 * CHANNELS));
    if (frames === 0) return;
    const view = new DataView(data.buffer, data.byteOffset, frames * 2 * CHANNELS);
    const buf = ctx.createBuffer(CHANNELS, frames, SAMPLE_RATE);
    for (let c = 0; c < CHANNELS; c++) {
      const ch = new Float32Array(frames);
      for (let i = 0; i < frames; i++) ch[i] = view.getInt16((i * CHANNELS + c) * 2, true) / 32768;
      buf.copyToChannel(ch, c);
    }
    this.schedule(buf);
  }

  private schedule(buf: AudioBuffer) {
    const ctx = this.ctx!;
    const now = ctx.currentTime;
    const { at, underrun, catchUp } = nextStart(this.playhead, now, this.opts.targetLatencyS, this.opts.maxLatencyS);
    if (underrun) this.stats.underruns++;
    if (catchUp) {
      this.stats.catchUps++;
      for (const old of this.sources) {
        try {
          old.stop();
        } catch {
          // not started yet or already stopped
        }
      }
      this.sources.clear();
    }
    const src = ctx.createBufferSource();
    src.buffer = buf;
    src.connect(this.gain ?? ctx.destination);
    src.onended = () => this.sources.delete(src);
    this.sources.add(src);
    src.start(at);
    this.playhead = at + buf.duration;
    this.stats.bufferedMs = Math.round((this.playhead - now) * 1000);
  }

  getStats(): AudioStats {
    return { ...this.stats, state: this.ctx?.state ?? "off" };
  }

  close() {
    this.closed = true;
    try {
      this.decoder?.close();
    } catch {
      // closed already
    }
    void this.ctx?.close().catch(() => {});
    this.ctx = null;
  }
}

/** Where the next block starts: right after the previous one, unless the buffer ran dry (start a
 * little ahead of now) or grew beyond `max` (drop the backlog). Pure, for tests. */
export function nextStart(playhead: number, now: number, target: number, max: number): { at: number; underrun: boolean; catchUp: boolean } {
  if (playhead < now) return { at: now + target, underrun: playhead > 0, catchUp: false };
  if (playhead - now > max) return { at: now + target, underrun: false, catchUp: true };
  return { at: playhead, underrun: false, catchUp: false };
}
