//! The ring sound on Windows: `PlaySoundW` from memory, asynchronous and looping, until stopped.

use windows::{
    core::PCWSTR,
    Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FLAGS, SND_LOOP, SND_MEMORY, SND_NODEFAULT},
};

use super::RingError;

/// `wav` must live for the whole program: Windows keeps reading it while the sound loops.
pub fn play_loop(wav: &'static [u8]) -> Result<(), RingError> {
    let ok = unsafe { PlaySoundW(PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT) };
    if ok.as_bool() {
        Ok(())
    } else {
        Err(RingError("Windows could not play the ring sound (is an audio device available?)".into()))
    }
}

pub fn stop() {
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
}
