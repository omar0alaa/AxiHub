//! Image conversions for the clipboard: Windows device-independent bitmaps (`CF_DIB`,
//! `CF_DIBV5`) to and from RGBA, and RGBA to and from PNG. Pure functions, so they are tested
//! without a desktop session.

/// 8-bit RGBA pixels, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const INFO_HEADER: usize = 40;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    u32_at(b, at).map(|v| v as i32)
}

/// One channel out of a pixel by its bit mask, scaled to 8 bits.
fn channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = (mask >> shift).count_ones();
    let raw = (value & mask) >> shift;
    if bits >= 8 {
        (raw >> (bits - 8)) as u8
    } else {
        // Widen, e.g. 5-bit 31 -> 255.
        let max = (1u32 << bits) - 1;
        ((raw * 255 + max / 2) / max) as u8
    }
}

/// A packed DIB (header, optional masks, pixels) as the clipboard holds it, to RGBA.
/// Handles 24 and 32 bits per pixel, `BI_RGB` and `BI_BITFIELDS`, bottom-up and top-down.
pub fn dib_to_rgba(dib: &[u8]) -> Result<Rgba, String> {
    let header = u32_at(dib, 0).ok_or("the bitmap is truncated")? as usize;
    if header < INFO_HEADER {
        return Err("old-style bitmaps (BITMAPCOREHEADER) are not supported".into());
    }
    let width = i32_at(dib, 4).ok_or("the bitmap is truncated")?;
    let height = i32_at(dib, 8).ok_or("the bitmap is truncated")?;
    let bits = u16_at(dib, 14).ok_or("the bitmap is truncated")?;
    let compression = u32_at(dib, 16).ok_or("the bitmap is truncated")?;
    if width <= 0 || height == 0 {
        return Err("the bitmap has no pixels".into());
    }
    if bits != 24 && bits != 32 {
        return Err(format!("{bits}-bit bitmaps are not supported"));
    }
    if compression != BI_RGB && compression != BI_BITFIELDS {
        return Err("compressed bitmaps are not supported".into());
    }
    let top_down = height < 0;
    let width = width as u32;
    let height = height.unsigned_abs();

    // Masks: inside a V4/V5 header, or right after a plain 40-byte header.
    let (masks, pixels_at) = if compression == BI_BITFIELDS {
        let at = if header >= 52 { 40 } else { header };
        let r = u32_at(dib, at).ok_or("the bitmap is truncated")?;
        let g = u32_at(dib, at + 4).ok_or("the bitmap is truncated")?;
        let b = u32_at(dib, at + 8).ok_or("the bitmap is truncated")?;
        let a = if header >= 56 { u32_at(dib, 52).unwrap_or(0) } else { 0 };
        (Some((r, g, b, a)), if header >= 52 { header } else { header + 12 })
    } else {
        (None, header)
    };

    let stride = (width as usize * bits as usize).div_ceil(32) * 4;
    let needed = pixels_at + stride * height as usize;
    if dib.len() < needed {
        return Err("the bitmap is truncated".into());
    }

    let mut out = vec![0u8; width as usize * height as usize * 4];
    let mut any_alpha = false;
    for y in 0..height as usize {
        let src_row = if top_down { y } else { height as usize - 1 - y };
        let row = &dib[pixels_at + src_row * stride..];
        for x in 0..width as usize {
            let o = (y * width as usize + x) * 4;
            let (r, g, b, a) = match (bits, masks) {
                (32, Some((rm, gm, bm, am))) => {
                    let v = u32::from_le_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]]);
                    (channel(v, rm), channel(v, gm), channel(v, bm), if am != 0 { channel(v, am) } else { 0 })
                }
                (32, None) => (row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3]),
                _ => (row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 0),
            };
            if a != 0 {
                any_alpha = true;
            }
            out[o..o + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    // Most programs leave the fourth byte at zero; that means opaque, not invisible.
    if !any_alpha {
        for px in out.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Ok(Rgba { width, height, pixels: out })
}

/// RGBA to a packed `CF_DIB`: a 40-byte header and 32-bit bottom-up BGRA rows.
pub fn rgba_to_dib(img: &Rgba) -> Vec<u8> {
    let (w, h) = (img.width as usize, img.height as usize);
    let size_image = w * h * 4;
    let mut out = Vec::with_capacity(INFO_HEADER + size_image);
    out.extend_from_slice(&(INFO_HEADER as u32).to_le_bytes());
    out.extend_from_slice(&(img.width as i32).to_le_bytes());
    out.extend_from_slice(&(img.height as i32).to_le_bytes()); // positive: bottom-up
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&BI_RGB.to_le_bytes());
    out.extend_from_slice(&(size_image as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes()); // 72 dpi
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // colours used
    out.extend_from_slice(&0u32.to_le_bytes()); // important colours
    for y in (0..h).rev() {
        for x in 0..w {
            let p = &img.pixels[(y * w + x) * 4..(y * w + x) * 4 + 4];
            out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    out
}

pub fn encode_png(img: &Rgba) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, img.width, img.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| format!("could not encode the image: {e}"))?;
        writer.write_image_data(&img.pixels).map_err(|e| format!("could not encode the image: {e}"))?;
    }
    Ok(out)
}

pub fn decode_png(data: &[u8]) -> Result<Rgba, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("not a readable PNG: {e}"))?;
    let size = reader.output_buffer_size().ok_or("the PNG is too large")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("not a readable PNG: {e}"))?;
    let (w, h) = (info.width, info.height);
    let src = &buf[..info.buffer_size()];
    let n = w as usize * h as usize;
    let mut pixels = Vec::with_capacity(n * 4);
    match info.color_type {
        png::ColorType::Rgba => pixels.extend_from_slice(&src[..n * 4]),
        png::ColorType::Rgb => {
            for p in src.as_chunks::<3>().0.iter().take(n) {
                pixels.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for p in src.as_chunks::<2>().0.iter().take(n) {
                pixels.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for p in src.iter().take(n) {
                pixels.extend_from_slice(&[*p, *p, *p, 255]);
            }
        }
        png::ColorType::Indexed => return Err("an indexed PNG was not expanded".into()),
    }
    Ok(Rgba { width: w, height: h, pixels })
}

/// Width and height from a PNG's header, without decoding it.
pub fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if data.get(..8)? != SIGNATURE || data.get(12..16)? != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

/// A small test image: a diagonal gradient with a transparent corner. Used by the developer panel.
pub fn test_pattern(width: u32, height: u32) -> Rgba {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = (x * 255 / width.max(1)) as u8;
            let g = (y * 255 / height.max(1)) as u8;
            let a = if x < width / 4 && y < height / 4 { 0 } else { 255 };
            pixels.extend_from_slice(&[r, g, 160, a]);
        }
    }
    Rgba { width, height, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(width: i32, height: i32, bits: u16, compression: u32) -> Vec<u8> {
        let mut h = Vec::new();
        h.extend_from_slice(&40u32.to_le_bytes());
        h.extend_from_slice(&width.to_le_bytes());
        h.extend_from_slice(&height.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&bits.to_le_bytes());
        h.extend_from_slice(&compression.to_le_bytes());
        h.extend_from_slice(&[0u8; 20]);
        h
    }

    #[test]
    fn reads_a_24_bit_bottom_up_bitmap_with_row_padding() {
        // 1×2: bottom row first. Each 3-byte row is padded to 4 bytes.
        let mut dib = header(1, 2, 24, BI_RGB);
        dib.extend_from_slice(&[255, 0, 0, 0]); // bottom row: blue
        dib.extend_from_slice(&[0, 0, 255, 0]); // top row: red
        let img = dib_to_rgba(&dib).unwrap();
        assert_eq!((img.width, img.height), (1, 2));
        assert_eq!(img.pixels, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn reads_32_bit_bitfields_top_down_and_keeps_zero_alpha_opaque() {
        let mut dib = header(2, -1, 32, BI_BITFIELDS);
        for m in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff] {
            dib.extend_from_slice(&m.to_le_bytes());
        }
        dib.extend_from_slice(&0x0010_2030u32.to_le_bytes());
        dib.extend_from_slice(&0x00ff_ffffu32.to_le_bytes());
        let img = dib_to_rgba(&dib).unwrap();
        assert_eq!(img.pixels, vec![0x10, 0x20, 0x30, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn keeps_real_alpha() {
        let mut dib = header(1, 1, 32, BI_RGB);
        dib.extend_from_slice(&[10, 20, 30, 128]);
        assert_eq!(dib_to_rgba(&dib).unwrap().pixels, vec![30, 20, 10, 128]);
    }

    #[test]
    fn rejects_truncated_and_unsupported_bitmaps() {
        assert!(dib_to_rgba(&[1, 2, 3]).is_err());
        let mut dib = header(4, 4, 32, BI_RGB);
        dib.extend_from_slice(&[0; 8]);
        assert!(dib_to_rgba(&dib).is_err());
        assert!(dib_to_rgba(&header(1, 1, 8, BI_RGB)).is_err());
        assert!(dib_to_rgba(&header(1, 1, 32, 1)).is_err());
    }

    #[test]
    fn round_trips_through_a_dib_and_a_png() {
        let img = test_pattern(7, 5);
        let back = dib_to_rgba(&rgba_to_dib(&img)).unwrap();
        assert_eq!(back, img);
        let png = encode_png(&img).unwrap();
        assert_eq!(png_dimensions(&png), Some((7, 5)));
        assert_eq!(decode_png(&png).unwrap(), img);
    }

    #[test]
    fn widens_narrow_channels() {
        assert_eq!(channel(0x1f, 0x1f), 255);
        assert_eq!(channel(0, 0x1f), 0);
        assert_eq!(channel(0xff00, 0xff00), 255);
    }
}
