// H.264 helpers for WebCodecs: split Annex B into NAL units, read the SPS (codec string and
// size), build the avcC "description" and turn Annex B frames into length-prefixed (AVC) ones.
//
// The device's encoder sends Annex B (start codes). Chromium's VideoDecoder accepts Annex B when
// no description is given, but WebKit's (WebKitGTK on Linux) expects the AVC format with an avcC
// description, as the WebCodecs AVC registration describes. Converting here makes one path work
// in both engines; the cost is one copy of each frame.

export const NAL_SLICE = 1;
export const NAL_IDR = 5;
export const NAL_SEI = 6;
export const NAL_SPS = 7;
export const NAL_PPS = 8;
export const NAL_AUD = 9;

export function nalType(nal: Uint8Array): number {
  return (nal[0] ?? 0) & 0x1f;
}

/** The NAL units of an Annex B buffer (start codes of 3 or 4 bytes), without their start codes. */
export function splitAnnexB(buf: Uint8Array): Uint8Array[] {
  const out: Uint8Array[] = [];
  const n = buf.length;
  let i = 0;
  let start = -1;
  while (i + 2 < n) {
    if (buf[i] === 0 && buf[i + 1] === 0 && buf[i + 2] === 1) {
      if (start >= 0) {
        let end = i;
        // A 4-byte start code's leading zero belongs to the start code, not the previous NAL.
        while (end > start && buf[end - 1] === 0) end--;
        if (end > start) out.push(buf.subarray(start, end));
      }
      i += 3;
      start = i;
    } else {
      i++;
    }
  }
  if (start >= 0 && start < n) out.push(buf.subarray(start, n));
  else if (start < 0 && n > 0) out.push(buf); // no start code at all: one raw NAL
  return out;
}

/** Removes emulation-prevention bytes (00 00 03 -> 00 00) so the RBSP can be read bit by bit. */
export function unescapeRbsp(nal: Uint8Array): Uint8Array {
  const out = new Uint8Array(nal.length);
  let o = 0;
  let zeros = 0;
  for (let i = 0; i < nal.length; i++) {
    const b = nal[i]!;
    if (zeros >= 2 && b === 3) {
      zeros = 0;
      continue;
    }
    out[o++] = b;
    zeros = b === 0 ? zeros + 1 : 0;
  }
  return out.subarray(0, o);
}

class BitReader {
  private pos = 0;
  constructor(private readonly buf: Uint8Array) {}
  bit(): number {
    const byte = this.buf[this.pos >> 3];
    if (byte === undefined) throw new Error("SPS ended early");
    const v = (byte >> (7 - (this.pos & 7))) & 1;
    this.pos++;
    return v;
  }
  bits(n: number): number {
    let v = 0;
    for (let i = 0; i < n; i++) v = v * 2 + this.bit();
    return v;
  }
  ue(): number {
    let zeros = 0;
    while (this.bit() === 0) {
      zeros++;
      if (zeros > 31) throw new Error("bad exp-Golomb code");
    }
    return (2 ** zeros - 1) + this.bits(zeros);
  }
  se(): number {
    const k = this.ue();
    return k % 2 === 1 ? (k + 1) / 2 : -(k / 2);
  }
}

export type SpsInfo = {
  profileIdc: number;
  constraintFlags: number;
  levelIdc: number;
  width: number;
  height: number;
};

function skipScalingList(r: BitReader, size: number) {
  let last = 8;
  let next = 8;
  for (let j = 0; j < size; j++) {
    if (next !== 0) next = (last + r.se() + 256) % 256;
    last = next === 0 ? last : next;
  }
}

/** Reads profile, level and the cropped picture size from an SPS NAL (with its header byte). */
export function parseSps(nal: Uint8Array): SpsInfo {
  const rbsp = unescapeRbsp(nal);
  const profileIdc = rbsp[1] ?? 0;
  const constraintFlags = rbsp[2] ?? 0;
  const levelIdc = rbsp[3] ?? 0;
  const r = new BitReader(rbsp.subarray(4));
  r.ue(); // seq_parameter_set_id
  let chromaFormatIdc = 1;
  if ([100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].includes(profileIdc)) {
    chromaFormatIdc = r.ue();
    if (chromaFormatIdc === 3) r.bit(); // separate_colour_plane_flag
    r.ue(); // bit_depth_luma_minus8
    r.ue(); // bit_depth_chroma_minus8
    r.bit(); // qpprime_y_zero_transform_bypass_flag
    if (r.bit()) {
      const count = chromaFormatIdc !== 3 ? 8 : 12;
      for (let i = 0; i < count; i++) {
        if (r.bit()) skipScalingList(r, i < 6 ? 16 : 64);
      }
    }
  }
  r.ue(); // log2_max_frame_num_minus4
  const pocType = r.ue();
  if (pocType === 0) {
    r.ue();
  } else if (pocType === 1) {
    r.bit();
    r.se();
    r.se();
    const n = r.ue();
    for (let i = 0; i < n; i++) r.se();
  }
  r.ue(); // max_num_ref_frames
  r.bit(); // gaps_in_frame_num_value_allowed_flag
  const widthMbs = r.ue() + 1;
  const heightMapUnits = r.ue() + 1;
  const frameMbsOnly = r.bit();
  if (!frameMbsOnly) r.bit(); // mb_adaptive_frame_field_flag
  r.bit(); // direct_8x8_inference_flag
  let cropL = 0;
  let cropR = 0;
  let cropT = 0;
  let cropB = 0;
  if (r.bit()) {
    cropL = r.ue();
    cropR = r.ue();
    cropT = r.ue();
    cropB = r.ue();
  }
  const subW = chromaFormatIdc === 1 || chromaFormatIdc === 2 ? 2 : 1;
  const subH = chromaFormatIdc === 1 ? 2 : 1;
  const cropUnitX = chromaFormatIdc === 0 ? 1 : subW;
  const cropUnitY = (chromaFormatIdc === 0 ? 1 : subH) * (2 - frameMbsOnly);
  const width = widthMbs * 16 - (cropL + cropR) * cropUnitX;
  const height = (2 - frameMbsOnly) * heightMapUnits * 16 - (cropT + cropB) * cropUnitY;
  return { profileIdc, constraintFlags, levelIdc, width, height };
}

const hex2 = (n: number) => n.toString(16).padStart(2, "0");

/** The WebCodecs codec string, `avc1.PPCCLL`. */
export function codecString(sps: SpsInfo): string {
  return `avc1.${hex2(sps.profileIdc)}${hex2(sps.constraintFlags)}${hex2(sps.levelIdc)}`;
}

/** An AVCDecoderConfigurationRecord (ISO/IEC 14496-15) from one SPS and one or more PPS. */
export function buildAvcC(sps: Uint8Array, ppsList: Uint8Array[]): Uint8Array {
  const size = 8 + sps.length + 1 + ppsList.reduce((a, p) => a + 2 + p.length, 0);
  const out = new Uint8Array(size);
  let o = 0;
  out[o++] = 1; // configurationVersion
  out[o++] = sps[1] ?? 0; // AVCProfileIndication
  out[o++] = sps[2] ?? 0; // profile_compatibility
  out[o++] = sps[3] ?? 0; // AVCLevelIndication
  out[o++] = 0xff; // 6 bits reserved + lengthSizeMinusOne = 3 (4-byte lengths)
  out[o++] = 0xe1; // 3 bits reserved + 1 SPS
  out[o++] = sps.length >> 8;
  out[o++] = sps.length & 0xff;
  out.set(sps, o);
  o += sps.length;
  out[o++] = ppsList.length;
  for (const p of ppsList) {
    out[o++] = p.length >> 8;
    out[o++] = p.length & 0xff;
    out.set(p, o);
    o += p.length;
  }
  return out;
}

/** NAL units as 4-byte big-endian length + NAL (the AVC format a description goes with). */
export function toAvcc(nals: Uint8Array[]): Uint8Array {
  const size = nals.reduce((a, n) => a + 4 + n.length, 0);
  const out = new Uint8Array(size);
  let o = 0;
  for (const n of nals) {
    out[o++] = (n.length >>> 24) & 0xff;
    out[o++] = (n.length >>> 16) & 0xff;
    out[o++] = (n.length >>> 8) & 0xff;
    out[o++] = n.length & 0xff;
    out.set(n, o);
    o += n.length;
  }
  return out;
}

export type DecoderSetup = {
  codec: string;
  description: Uint8Array;
  sps: SpsInfo;
  /** Annex B form of the parameter sets, for decoders fed Annex B. */
  annexB: Uint8Array;
};

/** The decoder configuration from a configuration packet (SPS and PPS, Annex B). */
export function setupFromConfig(config: Uint8Array): DecoderSetup | null {
  const nals = splitAnnexB(config);
  const sps = nals.find((n) => nalType(n) === NAL_SPS);
  const pps = nals.filter((n) => nalType(n) === NAL_PPS);
  if (!sps || pps.length === 0) return null;
  const info = parseSps(sps);
  return { codec: codecString(info), description: buildAvcC(sps, pps), sps: info, annexB: config };
}

/** A frame in AVC format, without parameter sets or access-unit delimiters (the description
 * carries the parameter sets). Also says whether it contains an IDR slice. */
export function frameToAvcc(annexB: Uint8Array): { data: Uint8Array; idr: boolean; inlineConfig: Uint8Array[] } {
  const nals = splitAnnexB(annexB);
  const keep: Uint8Array[] = [];
  const inlineConfig: Uint8Array[] = [];
  let idr = false;
  for (const n of nals) {
    const t = nalType(n);
    if (t === NAL_SPS || t === NAL_PPS) inlineConfig.push(n);
    else if (t !== NAL_AUD) keep.push(n);
    if (t === NAL_IDR) idr = true;
  }
  return { data: toAvcc(keep), idr, inlineConfig };
}

/** Annex B from NAL units (start code 00 00 00 01 before each). */
export function toAnnexB(nals: Uint8Array[]): Uint8Array {
  const size = nals.reduce((a, n) => a + 4 + n.length, 0);
  const out = new Uint8Array(size);
  let o = 0;
  for (const n of nals) {
    out.set([0, 0, 0, 1], o);
    o += 4;
    out.set(n, o);
    o += n.length;
  }
  return out;
}

export function sameBytes(a: Uint8Array | null | undefined, b: Uint8Array | null | undefined): boolean {
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}
