//! A tiny H.264 encoder for the simulated phone's screen: constrained baseline, CAVLC, no real
//! compression. A key frame is an IDR picture of I_PCM macroblocks (raw samples); a delta frame
//! is a P picture where unchanged macroblocks are skipped (`mb_skip_run`) and changed ones are
//! I_PCM again. That is a valid stream every conforming decoder accepts (WebCodecs, ffmpeg,
//! MediaCodec), cheap to write by hand, and small enough on a local network for a test pattern
//! where little moves. Not for real video: a full key frame is width × height × 1.5 bytes.
//!
//! Output is Annex B (`00 00 00 01` start codes), with emulation prevention. `config()` is the
//! SPS and PPS; every key frame should follow a `config()` packet.

/// Writes bits most significant first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    cur: u8,
    n: u8,
}

impl Bits {
    fn bit(&mut self, b: bool) {
        self.cur = (self.cur << 1) | b as u8;
        self.n += 1;
        if self.n == 8 {
            self.out.push(self.cur);
            self.cur = 0;
            self.n = 0;
        }
    }

    fn bits(&mut self, v: u32, count: u8) {
        for i in (0..count).rev() {
            self.bit((v >> i) & 1 == 1);
        }
    }

    /// Unsigned Exp-Golomb.
    fn ue(&mut self, v: u32) {
        let x = v as u64 + 1;
        let len = 64 - x.leading_zeros() as u8;
        for _ in 0..len - 1 {
            self.bit(false);
        }
        for i in (0..len).rev() {
            self.bit((x >> i) & 1 == 1);
        }
    }

    /// Signed Exp-Golomb.
    fn se(&mut self, v: i32) {
        let m = if v > 0 { 2 * v as u32 - 1 } else { (-2 * v) as u32 };
        self.ue(m);
    }

    fn aligned(&self) -> bool {
        self.n == 0
    }

    fn align_zero(&mut self) {
        while !self.aligned() {
            self.bit(false);
        }
    }

    fn byte(&mut self, b: u8) {
        debug_assert!(self.aligned());
        self.out.push(b);
    }

    /// `rbsp_trailing_bits`: a one, then zeros to the byte boundary.
    fn trailing(mut self) -> Vec<u8> {
        self.bit(true);
        self.align_zero();
        self.out
    }
}

/// A NAL unit with its start code, the header byte and emulation prevention.
fn nal(ref_idc: u8, kind: u8, rbsp: &[u8]) -> Vec<u8> {
    let mut out = vec![0, 0, 0, 1, (ref_idc << 5) | kind];
    let mut zeros = 0;
    for &b in rbsp {
        if zeros >= 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        out.push(b);
        zeros = if b == 0 { zeros + 1 } else { 0 };
    }
    out
}

/// A picture in YUV 4:2:0, the size a multiple of 16.
#[derive(Clone)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

impl Frame {
    pub fn new(width: usize, height: usize) -> Frame {
        assert!(width.is_multiple_of(16) && height.is_multiple_of(16) && width > 0 && height > 0);
        Frame { width, height, y: vec![16; width * height], u: vec![128; width * height / 4], v: vec![128; width * height / 4] }
    }

    /// Sets one pixel from RGB (BT.601, limited range; chroma from the top-left pixel of each 2×2).
    pub fn put(&mut self, x: usize, y: usize, rgb: [u8; 3]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let (r, g, b) = (rgb[0] as i32, rgb[1] as i32, rgb[2] as i32);
        let yy = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
        self.y[y * self.width + x] = yy.clamp(1, 254) as u8;
        if x.is_multiple_of(2) && y.is_multiple_of(2) {
            let u = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
            let i = (y / 2) * (self.width / 2) + x / 2;
            self.u[i] = u.clamp(1, 254) as u8;
            self.v[i] = v.clamp(1, 254) as u8;
        }
    }

    pub fn fill(&mut self, x0: usize, y0: usize, w: usize, h: usize, rgb: [u8; 3]) {
        for y in y0..(y0 + h).min(self.height) {
            for x in x0..(x0 + w).min(self.width) {
                self.put(x, y, rgb);
            }
        }
    }

    fn mbs(&self) -> (usize, usize) {
        (self.width / 16, self.height / 16)
    }

    fn mb_equal(&self, other: &Frame, mx: usize, my: usize) -> bool {
        let w = self.width;
        for r in 0..16 {
            let o = (my * 16 + r) * w + mx * 16;
            if self.y[o..o + 16] != other.y[o..o + 16] {
                return false;
            }
        }
        let cw = w / 2;
        for r in 0..8 {
            let o = (my * 8 + r) * cw + mx * 8;
            if self.u[o..o + 8] != other.u[o..o + 8] || self.v[o..o + 8] != other.v[o..o + 8] {
                return false;
            }
        }
        true
    }

    /// `pcm_sample_*` of one macroblock (samples are kept within 1..254 by `put`).
    fn write_pcm(&self, b: &mut Bits, mx: usize, my: usize) {
        b.align_zero();
        let w = self.width;
        for r in 0..16 {
            for c in 0..16 {
                b.byte(self.y[(my * 16 + r) * w + mx * 16 + c].max(1));
            }
        }
        let cw = w / 2;
        for plane in [&self.u, &self.v] {
            for r in 0..8 {
                for c in 0..8 {
                    b.byte(plane[(my * 8 + r) * cw + mx * 8 + c].max(1));
                }
            }
        }
    }
}

/// Encodes a sequence of frames of one size.
pub struct Encoder {
    width: usize,
    height: usize,
    frame_num: u32,
    idr_id: u32,
    last: Option<Frame>,
}

/// `log2_max_frame_num_minus4` + 4: frame numbers count modulo 256.
const FRAME_NUM_BITS: u8 = 8;

impl Encoder {
    pub fn new(width: usize, height: usize) -> Encoder {
        Encoder { width, height, frame_num: 0, idr_id: 0, last: None }
    }

    /// The SPS and PPS (the `config` packet).
    pub fn config(&self) -> Vec<u8> {
        let (mw, mh) = (self.width / 16, self.height / 16);
        let mut s = Bits::default();
        s.bits(66, 8); // profile_idc: baseline
        s.bits(0b1100_0000, 8); // constraint_set0 and set1: constrained baseline
        s.bits(40, 8); // level 4.0
        s.ue(0); // seq_parameter_set_id
        s.ue(FRAME_NUM_BITS as u32 - 4); // log2_max_frame_num_minus4
        s.ue(2); // pic_order_cnt_type 2: output order is decoding order
        s.ue(1); // max_num_ref_frames
        s.bit(false); // gaps_in_frame_num_value_allowed_flag
        s.ue(mw as u32 - 1);
        s.ue(mh as u32 - 1);
        s.bit(true); // frame_mbs_only_flag
        s.bit(true); // direct_8x8_inference_flag
        s.bit(false); // frame_cropping_flag
        s.bit(false); // vui_parameters_present_flag
        let mut out = nal(3, 7, &s.trailing());
        let mut p = Bits::default();
        p.ue(0); // pic_parameter_set_id
        p.ue(0); // seq_parameter_set_id
        p.bit(false); // entropy_coding_mode_flag: CAVLC
        p.bit(false); // bottom_field_pic_order_in_frame_present_flag
        p.ue(0); // num_slice_groups_minus1
        p.ue(0); // num_ref_idx_l0_default_active_minus1
        p.ue(0); // num_ref_idx_l1_default_active_minus1
        p.bit(false); // weighted_pred_flag
        p.bits(0, 2); // weighted_bipred_idc
        p.se(0); // pic_init_qp_minus26
        p.se(0); // pic_init_qs_minus26
        p.se(0); // chroma_qp_index_offset
        p.bit(true); // deblocking_filter_control_present_flag
        p.bit(false); // constrained_intra_pred_flag
        p.bit(false); // redundant_pic_cnt_present_flag
        out.extend(nal(3, 8, &p.trailing()));
        out
    }

    /// Encodes a frame: an IDR picture when `key` (or the first), else a P picture that skips
    /// what did not change. Returns the access unit and whether it is a key frame.
    pub fn encode(&mut self, f: &Frame, key: bool) -> (Vec<u8>, bool) {
        assert_eq!((f.width, f.height), (self.width, self.height));
        let key = key || self.last.is_none();
        let (mw, mh) = f.mbs();
        let mut b = Bits::default();
        b.ue(0); // first_mb_in_slice
        if key {
            self.frame_num = 0;
            b.ue(7); // slice_type: I (all slices)
            b.ue(0); // pic_parameter_set_id
            b.bits(0, FRAME_NUM_BITS); // frame_num
            b.ue(self.idr_id % 65_536); // idr_pic_id
            self.idr_id += 1;
            b.bit(false); // no_output_of_prior_pics_flag
            b.bit(false); // long_term_reference_flag
            b.se(0); // slice_qp_delta
            b.ue(1); // disable_deblocking_filter_idc
            for my in 0..mh {
                for mx in 0..mw {
                    b.ue(25); // mb_type I_PCM
                    f.write_pcm(&mut b, mx, my);
                }
            }
        } else {
            self.frame_num = (self.frame_num + 1) % (1 << FRAME_NUM_BITS);
            b.ue(5); // slice_type: P (all slices)
            b.ue(0); // pic_parameter_set_id
            b.bits(self.frame_num, FRAME_NUM_BITS);
            b.bit(false); // num_ref_idx_active_override_flag
            b.bit(false); // ref_pic_list_modification_flag_l0
            b.bit(false); // adaptive_ref_pic_marking_mode_flag
            b.se(0); // slice_qp_delta
            b.ue(1); // disable_deblocking_filter_idc
            let last = self.last.as_ref().expect("a reference");
            let mut skip = 0u32;
            for my in 0..mh {
                for mx in 0..mw {
                    if f.mb_equal(last, mx, my) {
                        skip += 1;
                        continue;
                    }
                    b.ue(skip); // mb_skip_run
                    skip = 0;
                    b.ue(30); // mb_type in a P slice: 5 + 25 = I_PCM
                    f.write_pcm(&mut b, mx, my);
                }
            }
            if skip > 0 {
                b.ue(skip);
            }
        }
        self.last = Some(f.clone());
        let ref_idc = if key { 3 } else { 2 };
        (nal(ref_idc, if key { 5 } else { 1 }, &b.trailing()), key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_golomb_and_emulation_prevention() {
        let mut b = Bits::default();
        for v in [0, 1, 2, 3, 7, 25, 30] {
            b.ue(v);
        }
        // 1 | 010 | 011 | 00100 | 0001000 | 000011010 | 000011111
        let out = b.trailing();
        assert_eq!(out[0], 0b1010_0110);
        let n = nal(3, 5, &[0, 0, 1, 0, 0, 0, 0, 0, 3]);
        assert_eq!(n, vec![0, 0, 0, 1, 0x65, 0, 0, 3, 1, 0, 0, 3, 0, 0, 3, 0, 3]);
    }

    #[test]
    fn delta_frames_skip_what_did_not_change() {
        let mut f = Frame::new(64, 48);
        let mut e = Encoder::new(64, 48);
        let (k, key) = e.encode(&f, false);
        assert!(key && k.len() > 64 * 48 * 3 / 2, "an I_PCM picture holds every sample");
        let (same, key) = e.encode(&f, false);
        assert!(!key && same.len() < 16, "nothing changed: one skip run");
        f.fill(0, 0, 8, 8, [255, 0, 0]);
        let (one, _) = e.encode(&f, false);
        assert!(one.len() > 384 && one.len() < 2 * 384, "one macroblock: {}", one.len());
        assert!(e.config().starts_with(&[0, 0, 0, 1, 0x67, 66, 0xC0, 40]));
    }
}
