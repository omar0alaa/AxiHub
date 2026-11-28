import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { H264Decoder, type FrameMeta } from "./decoder";
import { toAnnexB } from "./h264";
import { makeSps } from "./testSps";

// Node has no WebCodecs: a stand-in VideoDecoder records what it is asked to do.
type Configured = { codec: string; description?: Uint8Array; codedWidth?: number; codedHeight?: number; hardwareAcceleration?: string };
class FakeDecoder {
  static all: FakeDecoder[] = [];
  state: "unconfigured" | "configured" | "closed" = "unconfigured";
  decodeQueueSize = 0;
  configs: Configured[] = [];
  chunks: { type: string; timestamp: number; data: Uint8Array }[] = [];
  constructor(readonly init: { output: (f: unknown) => void; error: (e: DOMException) => void }) {
    FakeDecoder.all.push(this);
  }
  configure(c: Configured) {
    this.configs.push(c);
    this.state = "configured";
  }
  decode(chunk: { type: string; timestamp: number; data: Uint8Array }) {
    this.chunks.push(chunk);
  }
  reset() {
    this.state = "unconfigured";
    this.decodeQueueSize = 0;
  }
  close() {
    this.state = "closed";
  }
  emit(timestamp: number) {
    this.init.output({ timestamp, close() {} });
  }
}
class FakeChunk {
  type: string;
  timestamp: number;
  data: Uint8Array;
  constructor(init: { type: string; timestamp: number; data: Uint8Array }) {
    this.type = init.type;
    this.timestamp = init.timestamp;
    this.data = init.data;
  }
}

const g = globalThis as Record<string, unknown>;
beforeEach(() => {
  FakeDecoder.all = [];
  g.VideoDecoder = FakeDecoder;
  g.EncodedVideoChunk = FakeChunk;
});
afterEach(() => {
  delete g.VideoDecoder;
  delete g.EncodedVideoChunk;
});

// Valid SPSs (Baseline, portrait and rotated) and a PPS.
const sps320 = makeSps({ profile: 66, level: 0x1e, width: 320, height: 240, constraint: 0xc0 });
const sps240 = makeSps({ profile: 66, level: 0x1e, width: 240, height: 320, constraint: 0xc0 });
const pps = new Uint8Array([0x68, 0xce, 0x3c, 0x80]);
const idr = toAnnexB([new Uint8Array([0x65, 0x88, 0x84, 0x00])]);
const slice = toAnnexB([new Uint8Array([0x41, 0x9a, 0x02])]);
const meta = (ptsUs: number): FrameMeta => ({ seq: 0, ptsUs, shellReceivedMs: 0, shellSentMs: 0, pageReceivedMs: 0, decodeStartMs: 0 });

function make(maxQueue = 4) {
  const events = { frames: [] as number[], keyRequests: 0, errors: [] as string[], configured: [] as string[] };
  const d = new H264Decoder(
    {
      frame: (_f, m) => events.frames.push(m.ptsUs),
      needKeyFrame: () => events.keyRequests++,
      error: (m) => events.errors.push(m),
      configured: (c) => events.configured.push(c.codec),
    },
    { acceleration: "prefer-hardware", bitstream: "avc", maxQueue },
  );
  return { d, events };
}

describe("H264Decoder", () => {
  it("waits for a key frame, configures from the configuration packet, sends AVC", () => {
    const { d, events } = make();
    expect(d.decode(false, meta(1), slice)).toBe("waiting");
    d.config(toAnnexB([sps320, pps]));
    expect(d.decode(true, meta(2), idr)).toBe("decoded");
    const dec = FakeDecoder.all[0]!;
    expect(dec.configs).toHaveLength(1);
    expect(dec.configs[0]!.codec).toBe("avc1.42c01e");
    expect(dec.configs[0]!.description?.[0]).toBe(1);
    expect(dec.configs[0]!.hardwareAcceleration).toBe("prefer-hardware");
    expect(dec.chunks[0]!.type).toBe("key");
    expect([...dec.chunks[0]!.data]).toEqual([0, 0, 0, 4, 0x65, 0x88, 0x84, 0x00]);
    expect(d.decode(false, meta(3), slice)).toBe("decoded");
    expect(dec.chunks[1]!.type).toBe("delta");
    dec.emit(2);
    dec.emit(3);
    expect(events.frames).toEqual([2, 3]);
    expect(events.configured).toEqual(["avc1.42c01e"]);
    expect(d.dropped).toBe(1);
  });

  it("reconfigures only when the parameters change (a rotation)", () => {
    const { d } = make();
    d.config(toAnnexB([sps320, pps]));
    d.decode(true, meta(1), idr);
    d.config(toAnnexB([sps320, pps])); // the same again: no reconfigure
    d.decode(true, meta(2), idr);
    expect(FakeDecoder.all[0]!.configs).toHaveLength(1);
    d.config(toAnnexB([sps240, pps]));
    d.decode(true, meta(3), idr);
    expect(FakeDecoder.all[0]!.configs).toHaveLength(2);
  });

  it("drops frames when behind and asks for a key frame, then resumes there", () => {
    const { d, events } = make(2);
    d.config(toAnnexB([sps320, pps]));
    d.decode(true, meta(1), idr);
    const dec = FakeDecoder.all[0]!;
    dec.decodeQueueSize = 3;
    expect(d.decode(false, meta(2), slice)).toBe("dropped");
    expect(events.keyRequests).toBe(1);
    dec.decodeQueueSize = 0;
    expect(d.decode(false, meta(3), slice)).toBe("waiting");
    expect(d.decode(true, meta(4), idr)).toBe("decoded");
    expect(d.decode(false, meta(5), slice)).toBe("decoded");
  });

  it("recovers from a decoder error at the next key frame, without hardware the second time", () => {
    const { d, events } = make();
    d.config(toAnnexB([sps320, pps]));
    d.decode(true, meta(1), idr);
    FakeDecoder.all[0]!.init.error(new DOMException("hardware failed", "EncodingError"));
    expect(events.errors.length).toBe(1);
    expect(events.keyRequests).toBe(1);
    expect(d.decode(false, meta(2), slice)).toBe("waiting");
    expect(d.decode(true, meta(3), idr)).toBe("decoded");
    expect(FakeDecoder.all).toHaveLength(2);
    expect(FakeDecoder.all[1]!.configs[0]!.hardwareAcceleration).toBe("no-preference");
  });

  it("takes parameter sets sent inside a key frame as the configuration", () => {
    const { d } = make();
    expect(d.decode(true, meta(1), toAnnexB([sps320, pps, new Uint8Array([0x65, 1])]))).toBe("decoded");
    const dec = FakeDecoder.all[0]!;
    expect(dec.configs[0]!.codec).toBe("avc1.42c01e");
    expect([...dec.chunks[0]!.data]).toEqual([0, 0, 0, 2, 0x65, 1]);
  });

  it("feeds Annex B with the parameter sets in front of key frames when asked to", () => {
    const d = new H264Decoder({ frame: () => {}, needKeyFrame: () => {}, error: () => {}, configured: () => {} }, { acceleration: "no-preference", bitstream: "annexb", maxQueue: 4 });
    const config = toAnnexB([sps320, pps]);
    d.config(config);
    d.decode(true, meta(1), idr);
    const dec = FakeDecoder.all[0]!;
    expect(dec.configs[0]!.description).toBeUndefined();
    expect([...dec.chunks[0]!.data]).toEqual([...config, ...idr]);
  });
});
