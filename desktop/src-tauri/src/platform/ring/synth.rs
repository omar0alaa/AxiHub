//! The ring sound, synthesised. `sounds/ring.wav` is exactly what [`ring_wav`] produces; a test
//! checks that, and `cargo test -- --ignored write_bundled_sound` rewrites the file.
//!
//! It is original to AxiHub (no samples, no third-party material): two bars of four rising notes
//! (C6, E6, G6, C7) with a soft second harmonic, then a pause, about 1.9 seconds per loop. Being
//! generated from this code, it is under the project's own terms, and may also be used under
//! CC0 1.0.

pub const SAMPLE_RATE: u32 = 22_050;

const NOTES_HZ: [f32; 4] = [1046.50, 1318.51, 1567.98, 2093.00];
const NOTE_MS: u32 = 115;
const GAP_MS: u32 = 30;
const BAR_GAP_MS: u32 = 140;
const TAIL_MS: u32 = 650;
const AMPLITUDE: f32 = 0.82;

fn ms(ms: u32) -> usize {
    (SAMPLE_RATE as u64 * ms as u64 / 1000) as usize
}

/// The samples, 16-bit mono.
pub fn ring_samples() -> Vec<i16> {
    let mut out = Vec::new();
    for bar in 0..2 {
        for (i, hz) in NOTES_HZ.iter().enumerate() {
            let n = ms(NOTE_MS);
            let attack = ms(6);
            let release = ms(45);
            for s in 0..n {
                let t = s as f32 / SAMPLE_RATE as f32;
                let env = if s < attack {
                    s as f32 / attack as f32
                } else if s > n - release {
                    (n - s) as f32 / release as f32
                } else {
                    1.0
                };
                let tone = (2.0 * std::f32::consts::PI * hz * t).sin() * 0.8 + (2.0 * std::f32::consts::PI * hz * 2.0 * t).sin() * 0.2;
                out.push((tone * env * AMPLITUDE * i16::MAX as f32) as i16);
            }
            let gap = if i == NOTES_HZ.len() - 1 { if bar == 0 { BAR_GAP_MS } else { TAIL_MS } } else { GAP_MS };
            out.extend(std::iter::repeat_n(0i16, ms(gap)));
        }
    }
    out
}

/// A complete RIFF/WAVE file (PCM, 16-bit, mono).
pub fn ring_wav() -> Vec<u8> {
    let samples = ring_samples();
    let data_len = (samples.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data_len as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVE");
    w.extend_from_slice(b"fmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    w.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // bytes per second
    w.extend_from_slice(&2u16.to_le_bytes()); // block align
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_valid_wave_of_about_two_seconds() {
        let wav = ring_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()) as usize, wav.len() - 8);
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_len, wav.len() - 44);
        let seconds = data_len as f32 / 2.0 / SAMPLE_RATE as f32;
        assert!((1.6..2.2).contains(&seconds), "{seconds}");
    }

    #[test]
    fn is_loud_but_never_clips_and_starts_and_ends_silent() {
        let s = ring_samples();
        let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!(peak > 20_000 && peak < i16::MAX as u16);
        assert_eq!(s[0], 0);
        assert_eq!(*s.last().unwrap(), 0);
    }

    #[test]
    fn bundled_sound_matches_the_generator() {
        assert_eq!(super::super::RING_WAV, ring_wav().as_slice(), "run: cargo test -- --ignored write_bundled_sound");
    }

    #[test]
    #[ignore = "rewrites sounds/ring.wav"]
    fn write_bundled_sound() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("sounds").join("ring.wav");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, ring_wav()).unwrap();
    }
}
