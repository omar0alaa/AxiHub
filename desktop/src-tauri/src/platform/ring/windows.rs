//! The ring sound on Windows: `PlaySoundW` from memory, asynchronous and looping, until stopped.
//! An incoming call plays the system's own looping call sound instead (the sound scheme's
//! `Notification.Looping.Call`), and stays silent while Windows says not to disturb.

use windows::{
    core::{HSTRING, PCWSTR},
    Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FLAGS, SND_LOOP, SND_MEMORY, SND_NODEFAULT},
    Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP},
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

/// The sound scheme's looping call sound, until [`stop`]. Nothing plays when the scheme has none.
pub fn play_call_sound() -> Result<(), RingError> {
    let alias = HSTRING::from("Notification.Looping.Call");
    let ok = unsafe { PlaySoundW(PCWSTR(alias.as_ptr()), None, SND_ALIAS | SND_ASYNC | SND_LOOP | SND_NODEFAULT) };
    if ok.as_bool() {
        Ok(())
    } else {
        Err(RingError("Windows could not play the call sound".into()))
    }
}

/// Whether Windows asks apps not to make noise now: do not disturb, a presentation, a full-screen app.
pub fn quiet() -> bool {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(state) => state != QUNS_ACCEPTS_NOTIFICATIONS && state != QUNS_APP,
        Err(_) => false,
    }
}
