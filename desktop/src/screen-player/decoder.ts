// WebCodecs H.264 decoding for the player: configures from the stream's configuration packets,
// reconfigures when they change (rotation), drops frames when the decoder falls behind and asks
// for a key frame, and measures decode time.

import { frameToAvcc, sameBytes, setupFromConfig, toAnnexB, type DecoderSetup } from "./h264";

export type Acceleration = "prefer-hardware" | "no-preference" | "prefer-software";
export type Bitstream = "avc" | "annexb";

export type FrameMeta = {
  seq: number;
  ptsUs: number;
  shellReceivedMs: number;
  shellSentMs: number;
  pageReceivedMs: number;
  decodeStartMs: number;
};

export type DecoderEvents = {
  frame: (frame: VideoFrame, meta: FrameMeta, decodeMs: number) => void;
  /** The decoder needs a key frame (it fell behind, or it failed and was reset). */
  needKeyFrame: () => void;
  error: (message: string) => void;
  configured: (info: { codec: string; width: number; height: number; acceleration: Acceleration }) => void;
};

export type DecodeResult = "decoded" | "dropped" | "waiting";

export function webCodecsAvailable(): boolean {
  return typeof globalThis.VideoDecoder === "function" && typeof globalThis.EncodedVideoChunk === "function";
}

export class H264Decoder {
  private decoder: VideoDecoder | null = null;
  private setup: DecoderSetup | null = null;
  private pendingConfig: Uint8Array | null = null;
  private configuredWith: Uint8Array | null = null;
  private waitingKey = true;
  private metas: FrameMeta[] = [];
  private acceleration: Acceleration;
  private triedFallback = false;
  private closed = false;
  /** Frames not decoded because the decoder was behind or waiting for a key frame. */
  dropped = 0;
  decodeErrors = 0;

  constructor(
    private readonly on: DecoderEvents,
    private readonly opts: { acceleration: Acceleration; bitstream: Bitstream; maxQueue: number },
  ) {
    this.acceleration = opts.acceleration;
  }

  get queueSize(): number {
    return this.decoder?.decodeQueueSize ?? 0;
  }

  get codec(): string | null {
    return this.setup?.codec ?? null;
  }

  get currentAcceleration(): Acceleration {
    return this.acceleration;
  }

  /** A configuration packet (SPS/PPS). Applied with the next key frame. */
  config(data: Uint8Array) {
    this.pendingConfig = data.slice();
  }

  decode(key: boolean, meta: FrameMeta, annexB: Uint8Array): DecodeResult {
    if (this.closed) return "dropped";
    if (!key && this.waitingKey) {
      this.dropped++;
      return "waiting";
    }
    const converted = this.opts.bitstream === "avc" ? frameToAvcc(annexB) : null;
    if (key) {
      // Parameter sets sent inside the key frame count as a new configuration too.
      if (converted && converted.inlineConfig.length > 0) {
        const inline = toAnnexB(converted.inlineConfig);
        if (!sameBytes(inline, this.configuredWith)) this.pendingConfig = inline;
      }
      if (this.pendingConfig && !sameBytes(this.pendingConfig, this.configuredWith)) {
        if (!this.configure(this.pendingConfig)) return "dropped";
      }
      if (!this.decoder || this.decoder.state !== "configured") {
        this.dropped++;
        return "dropped";
      }
      if (this.queueSize > this.opts.maxQueue * 2) {
        // Far behind: start again from this key frame.
        this.decoder.reset();
        this.metas = [];
        this.configuredWith = null;
        if (!this.configure(this.pendingConfig ?? this.setup?.annexB ?? null)) return "dropped";
      }
      this.waitingKey = false;
    } else if (this.queueSize > this.opts.maxQueue) {
      this.dropped++;
      this.waitingKey = true;
      this.on.needKeyFrame();
      return "dropped";
    }
    const decoder = this.decoder;
    if (!decoder || decoder.state !== "configured") {
      this.dropped++;
      return "dropped";
    }
    let data: Uint8Array;
    if (converted) {
      data = converted.data;
    } else if (key && this.setup) {
      // Annex B decoders need the parameter sets in front of the key frame.
      const joined = new Uint8Array(this.setup.annexB.length + annexB.length);
      joined.set(this.setup.annexB, 0);
      joined.set(annexB, this.setup.annexB.length);
      data = joined;
    } else {
      data = annexB;
    }
    meta.decodeStartMs = performance.timeOrigin + performance.now();
    this.metas.push(meta);
    if (this.metas.length > 120) this.metas.splice(0, this.metas.length - 120);
    try {
      decoder.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp: meta.ptsUs, data }));
    } catch (e) {
      this.fail(`decode: ${String(e)}`);
      return "dropped";
    }
    return "decoded";
  }

  private configure(configPacket: Uint8Array | null): boolean {
    if (!configPacket) return false;
    const setup = setupFromConfig(configPacket);
    if (!setup) {
      this.on.error("The stream's configuration could not be read (no SPS/PPS).");
      return false;
    }
    if (!this.decoder || this.decoder.state === "closed") {
      this.decoder = new VideoDecoder({
        output: (frame) => this.output(frame),
        error: (e) => this.decoderError(e),
      });
    }
    const config: VideoDecoderConfig = {
      codec: setup.codec,
      codedWidth: setup.sps.width,
      codedHeight: setup.sps.height,
      hardwareAcceleration: this.acceleration,
      optimizeForLatency: true,
    };
    if (this.opts.bitstream === "avc") config.description = setup.description;
    try {
      this.decoder.configure(config);
    } catch (e) {
      this.on.error(`configure ${setup.codec}: ${String(e)}`);
      return false;
    }
    this.setup = setup;
    this.configuredWith = configPacket;
    this.pendingConfig = null;
    this.on.configured({ codec: setup.codec, width: setup.sps.width, height: setup.sps.height, acceleration: this.acceleration });
    return true;
  }

  private output(frame: VideoFrame) {
    const now = performance.timeOrigin + performance.now();
    let meta: FrameMeta | undefined;
    // Outputs come in decode order; skip metas of frames the decoder dropped.
    while (this.metas.length > 0) {
      const m = this.metas.shift()!;
      if (m.ptsUs === frame.timestamp) {
        meta = m;
        break;
      }
    }
    if (this.closed) {
      frame.close();
      return;
    }
    const m = meta ?? { seq: -1, ptsUs: frame.timestamp, shellReceivedMs: now, shellSentMs: now, pageReceivedMs: now, decodeStartMs: now };
    this.on.frame(frame, m, now - m.decodeStartMs);
  }

  private decoderError(e: DOMException) {
    this.decodeErrors++;
    // A hardware decoder that refuses the stream: try once more with any decoder.
    if (this.acceleration === "prefer-hardware" && !this.triedFallback) {
      this.triedFallback = true;
      this.acceleration = "no-preference";
    }
    this.fail(`${e.name}: ${e.message}`);
  }

  private fail(message: string) {
    this.on.error(message);
    try {
      this.decoder?.close();
    } catch {
      // already closed
    }
    this.decoder = null;
    this.configuredWith = null;
    if (this.setup) this.pendingConfig = this.setup.annexB;
    this.metas = [];
    this.waitingKey = true;
    if (!this.closed) this.on.needKeyFrame();
  }

  close() {
    this.closed = true;
    try {
      this.decoder?.close();
    } catch {
      // already closed
    }
    this.decoder = null;
    this.metas = [];
  }
}

export type DecodeSupport = {
  webcodecs: boolean;
  /** H.264 decodable with a hardware decoder (Chromium answers "prefer-hardware" strictly). */
  hardware: boolean | null;
  software: boolean | null;
  avcFormat: boolean | null;
};

/** What this web view can decode, for a typical stream (H.264 High, level 4.0, 1080 x 2400). */
export async function probeDecodeSupport(codec = "avc1.640028", width = 1080, height = 2400): Promise<DecodeSupport> {
  if (!webCodecsAvailable()) return { webcodecs: false, hardware: null, software: null, avcFormat: null };
  const ask = async (acc: Acceleration, description?: Uint8Array) => {
    try {
      const r = await VideoDecoder.isConfigSupported({ codec, codedWidth: width, codedHeight: height, hardwareAcceleration: acc, ...(description ? { description } : {}) });
      return r.supported === true;
    } catch {
      return null;
    }
  };
  // A minimal avcC for the AVC-format question (High profile, level 4.0, empty parameter sets).
  const avcc = new Uint8Array([1, 0x64, 0x00, 0x28, 0xff, 0xe0, 0x00]);
  const [hardware, software, avcFormat] = await Promise.all([ask("prefer-hardware"), ask("prefer-software"), ask("no-preference", avcc)]);
  return { webcodecs: true, hardware, software, avcFormat };
}
