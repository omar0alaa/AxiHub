// Test helper: H.264 sequence parameter sets written bit by bit, so parsing can be checked
// against known values and decoders can be fed valid configurations.

/** Writes an SPS the way an encoder would, so parsing can be checked against known values. */
class BitWriter {
  private bits: number[] = [];
  u(n: number, v: number) {
    for (let i = n - 1; i >= 0; i--) this.bits.push((v >> i) & 1);
  }
  ue(v: number) {
    const x = v + 1;
    const len = Math.floor(Math.log2(x));
    this.u(len, 0);
    this.u(len + 1, x);
  }
  se(v: number) {
    this.ue(v <= 0 ? -2 * v : 2 * v - 1);
  }
  bytes(): Uint8Array {
    const b = [...this.bits, 1]; // rbsp_stop_one_bit
    while (b.length % 8) b.push(0);
    const out = new Uint8Array(b.length / 8);
    for (let i = 0; i < b.length; i++) out[i >> 3]! |= b[i]! << (7 - (i & 7));
    return out;
  }
}

/** Adds emulation-prevention bytes, as an encoder must. */
function escape(rbsp: Uint8Array): Uint8Array {
  const out: number[] = [];
  let zeros = 0;
  for (const b of rbsp) {
    if (zeros >= 2 && b <= 3) {
      out.push(3);
      zeros = 0;
    }
    out.push(b);
    zeros = b === 0 ? zeros + 1 : 0;
  }
  return new Uint8Array(out);
}

export function makeSps(opts: { profile: number; level: number; width: number; height: number; constraint?: number }): Uint8Array {
  const w = new BitWriter();
  w.ue(0); // sps id
  if (opts.profile === 100) {
    w.ue(1); // chroma_format_idc 4:2:0
    w.ue(0);
    w.ue(0);
    w.u(1, 0);
    w.u(1, 0); // no scaling matrices
  }
  w.ue(0); // log2_max_frame_num_minus4
  w.ue(0); // pic_order_cnt_type
  w.ue(2); // log2_max_poc_lsb_minus4
  w.ue(1); // max_num_ref_frames
  w.u(1, 0);
  const mbsW = Math.ceil(opts.width / 16);
  const mbsH = Math.ceil(opts.height / 16);
  w.ue(mbsW - 1);
  w.ue(mbsH - 1);
  w.u(1, 1); // frame_mbs_only
  w.u(1, 1); // direct_8x8
  const cropR = (mbsW * 16 - opts.width) / 2;
  const cropB = (mbsH * 16 - opts.height) / 2;
  if (cropR || cropB) {
    w.u(1, 1);
    w.ue(0);
    w.ue(cropR);
    w.ue(0);
    w.ue(cropB);
  } else {
    w.u(1, 0);
  }
  w.u(1, 0); // no VUI
  const body = w.bytes();
  const rbsp = new Uint8Array([0x67, opts.profile, opts.constraint ?? 0, opts.level, ...body]);
  return escape(rbsp);
}
