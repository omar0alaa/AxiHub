//! The desktop shell's platform pieces for phase 2 (docs/09-phase2-contract.md, "What each
//! shell builds"). Each piece works on its own and knows nothing about the core:
//!
//! - [`clipboard`]: watch the local clipboard (text and images), tell content its source marked
//!   as private apart, and write received content without seeing it again as a local change.
//! - [`notify`]: present a synced notification as a system notification with reply, actions and
//!   dismiss, and withdraw it when it is dismissed elsewhere.
//! - [`files`]: file and folder pickers, "show in folder", and the default receive folder.
//! - [`ring`]: play the bundled ring sound in a loop until stopped.
//! - [`link`]: decide whether received text is a web link, and open it in the default browser.
//!
//! Windows is implemented now. Each piece that touches the OS has a `windows` module and a
//! `linux` module beside it, picked with `cfg`; the Linux ones are stubs that report
//! [`Unsupported`] and describe what goes there. The core is reached only through
//! `crate::phase2`, which is where the seam is.

pub mod clipboard;
pub mod files;
pub mod link;
pub mod notify;
pub mod ring;

/// A platform piece that this build cannot provide on this operating system yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub &'static str);

impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is not available on this system yet", self.0)
    }
}

impl std::error::Error for Unsupported {}

/// FNV-1a, 64 bit. Stable across runs and platforms; used for short, deterministic IDs
/// (toast tags, clipboard content hashes). Not a cryptographic hash.
pub fn fnv1a64(parts: &[&[u8]]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for b in *part {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Separator, so ("ab", "c") and ("a", "bc") differ.
        h ^= 0xff;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv_is_stable_and_separates_parts() {
        assert_eq!(fnv1a64(&[b"abc"]), fnv1a64(&[b"abc"]));
        assert_ne!(fnv1a64(&[b"ab", b"c"]), fnv1a64(&[b"a", b"bc"]));
    }
}
