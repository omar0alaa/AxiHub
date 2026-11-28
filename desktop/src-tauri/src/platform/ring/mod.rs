//! Ring: the bundled sound (`sounds/ring.wav`, see [`synth`] for its origin and licence) in a loop
//! until stopped.
//!
//! The contract asks for full volume and ignoring silent mode. On a computer the sound plays at
//! AxiHub's own volume in the mixer; raising the system volume is not done (it would change a
//! system setting behind the user's back).

// The generator of the bundled sound; only its tests run it (they also rewrite the file).
#[cfg(test)]
pub mod synth;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use self::windows as imp;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
use self::linux as imp;

use std::sync::Mutex;

/// The ring sound, embedded in the executable.
pub static RING_WAV: &[u8] = include_bytes!("../../../sounds/ring.wav");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingError(pub String);

impl std::fmt::Display for RingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RingError {}

impl From<super::Unsupported> for RingError {
    fn from(e: super::Unsupported) -> Self {
        RingError(e.to_string())
    }
}

/// Plays the ring sound. One at a time: starting while it plays does nothing.
#[derive(Default)]
pub struct RingPlayer {
    playing: Mutex<bool>,
}

impl RingPlayer {
    pub fn start(&self) -> Result<(), RingError> {
        let mut playing = self.playing.lock().unwrap();
        if *playing {
            return Ok(());
        }
        imp::play_loop(RING_WAV)?;
        *playing = true;
        Ok(())
    }

    pub fn stop(&self) {
        let mut playing = self.playing.lock().unwrap();
        if *playing {
            imp::stop();
            *playing = false;
        }
    }

    pub fn is_playing(&self) -> bool {
        *self.playing.lock().unwrap()
    }
}

/// An incoming call's sound: the system's looping call sound until stopped, or nothing while the
/// system asks for quiet (do not disturb). Shares Windows' one sound channel with [`RingPlayer`].
#[derive(Default)]
pub struct CallSound {
    playing: Mutex<bool>,
}

impl CallSound {
    /// Starts it unless it plays or the system asks for quiet. Returns whether it plays.
    pub fn start(&self) -> bool {
        let mut playing = self.playing.lock().unwrap();
        if *playing {
            return true;
        }
        if imp::quiet() {
            return false;
        }
        *playing = imp::play_call_sound().is_ok();
        *playing
    }

    pub fn stop(&self) {
        let mut playing = self.playing.lock().unwrap();
        if *playing {
            imp::stop();
            *playing = false;
        }
    }
}
