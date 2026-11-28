//! The ring sound on Linux: not built yet. The plan: write the WAV to the runtime directory once
//! and loop it through PipeWire or PulseAudio (`pw-play`, falling back to `paplay`) in a child
//! process that `stop` kills, or play it in-process with `rodio` if a dependency is preferred.

use super::RingError;
use crate::platform::Unsupported;

pub fn play_loop(_wav: &'static [u8]) -> Result<(), RingError> {
    Err(Unsupported("The ring sound").into())
}

pub fn stop() {}

pub fn play_call_sound() -> Result<(), RingError> {
    Err(Unsupported("The call sound").into())
}

pub fn quiet() -> bool {
    false
}
