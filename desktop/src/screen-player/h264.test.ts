import { describe, expect, it } from "vitest";
import { makeSps } from "./testSps";
import { buildAvcC, codecString, frameToAvcc, nalType, parseSps, sameBytes, setupFromConfig, splitAnnexB, toAnnexB, toAvcc, unescapeRbsp } from "./h264";

const pps = new Uint8Array([0x68, 0xce, 0x3c, 0x80]);

describe("Annex B", () => {
  it("splits 3- and 4-byte start codes", () => {
    const buf = new Uint8Array([0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 9, 9]);
    const nals = splitAnnexB(buf);
    expect(nals.map((n) => [...n])).toEqual([
      [0x67, 1, 2],
      [0x68, 3],
      [0x65, 9, 9],
    ]);
    expect(nals.map(nalType)).toEqual([7, 8, 5]);
  });

  it("round-trips through AVC and Annex B forms", () => {
    const nals = [new Uint8Array([0x65, 1, 2, 3]), new Uint8Array([0x41, 7])];
    const avcc = toAvcc(nals);
    expect([...avcc.subarray(0, 4)]).toEqual([0, 0, 0, 4]);
    expect([...avcc.subarray(8, 12)]).toEqual([0, 0, 0, 2]);
    expect(splitAnnexB(toAnnexB(nals)).map((n) => [...n])).toEqual(nals.map((n) => [...n]));
  });

  it("removes emulation prevention bytes", () => {
    expect([...unescapeRbsp(new Uint8Array([1, 0, 0, 3, 1, 0, 0, 3, 0]))]).toEqual([1, 0, 0, 1, 0, 0, 0]);
  });
});

describe("SPS", () => {
  it("reads a phone-sized High profile stream with cropping", () => {
    const sps = makeSps({ profile: 100, level: 0x28, width: 1080, height: 2400 });
    const info = parseSps(sps);
    expect(info).toEqual({ profileIdc: 100, constraintFlags: 0, levelIdc: 0x28, width: 1080, height: 2400 });
    expect(codecString(info)).toBe("avc1.640028");
  });

  it("reads a Baseline thumbnail stream", () => {
    const sps = makeSps({ profile: 66, level: 0x1f, width: 216, height: 480, constraint: 0xc0 });
    const info = parseSps(sps);
    expect([info.width, info.height]).toEqual([216, 480]);
    expect(codecString(info)).toBe("avc1.42c01f");
  });

  it("survives emulation prevention inside the SPS", () => {
    // 4096 wide makes runs of zero bits that need escaping.
    const sps = makeSps({ profile: 66, level: 0x33, width: 4096, height: 16 });
    expect(parseSps(sps).width).toBe(4096);
  });
});

describe("decoder setup", () => {
  it("builds avcC and a codec string from a configuration packet", () => {
    const sps = makeSps({ profile: 100, level: 0x28, width: 1080, height: 2400 });
    const config = toAnnexB([sps, pps]);
    const s = setupFromConfig(config)!;
    expect(s.codec).toBe("avc1.640028");
    expect(s.sps.width).toBe(1080);
    const d = s.description;
    expect([d[0], d[1], d[2], d[3], d[4], d[5]]).toEqual([1, 100, 0, 0x28, 0xff, 0xe1]);
    expect((d[6]! << 8) | d[7]!).toBe(sps.length);
    expect(sameBytes(d.subarray(8, 8 + sps.length), sps)).toBe(true);
    expect(d[8 + sps.length]).toBe(1);
    expect(sameBytes(buildAvcC(sps, [pps]), d)).toBe(true);
    expect(setupFromConfig(toAnnexB([pps]))).toBeNull();
  });

  it("converts a key frame, separating inline parameter sets and delimiters", () => {
    const sps = makeSps({ profile: 66, level: 0x1f, width: 320, height: 240 });
    const frame = toAnnexB([new Uint8Array([0x09, 0xf0]), sps, pps, new Uint8Array([0x65, 0x88, 0x84])]);
    const r = frameToAvcc(frame);
    expect(r.idr).toBe(true);
    expect(r.inlineConfig.length).toBe(2);
    expect([...r.data]).toEqual([0, 0, 0, 3, 0x65, 0x88, 0x84]);
    const delta = frameToAvcc(toAnnexB([new Uint8Array([0x41, 0x9a])]));
    expect(delta.idr).toBe(false);
  });
});
