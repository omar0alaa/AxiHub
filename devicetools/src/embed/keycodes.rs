//! Android key codes (`android.view.KeyEvent.KEYCODE_*`) and meta-state bits for
//! [`super::Control::key`]. Only the ones AxiHub sends by name are listed; any other Android key
//! code can be passed as a number (the web player's key map carries the full table).

pub const HOME: u32 = 3;
pub const BACK: u32 = 4;
pub const DPAD_UP: u32 = 19;
pub const DPAD_DOWN: u32 = 20;
pub const DPAD_LEFT: u32 = 21;
pub const DPAD_RIGHT: u32 = 22;
pub const VOLUME_UP: u32 = 24;
pub const VOLUME_DOWN: u32 = 25;
pub const POWER: u32 = 26;
pub const TAB: u32 = 61;
pub const SPACE: u32 = 62;
pub const ENTER: u32 = 66;
pub const DEL: u32 = 67;
pub const MENU: u32 = 82;
pub const NOTIFICATION: u32 = 83;
pub const ESCAPE: u32 = 111;
pub const FORWARD_DEL: u32 = 112;
pub const VOLUME_MUTE: u32 = 164;
pub const APP_SWITCH: u32 = 187;
pub const WAKEUP: u32 = 224;
pub const SLEEP: u32 = 223;
pub const COPY: u32 = 278;
pub const PASTE: u32 = 279;
pub const CUT: u32 = 277;

/// `KeyEvent.META_*` bits.
pub mod meta {
    pub const SHIFT_ON: u32 = 0x01;
    pub const ALT_ON: u32 = 0x02;
    pub const SYM_ON: u32 = 0x04;
    pub const FUNCTION_ON: u32 = 0x08;
    pub const ALT_LEFT_ON: u32 = 0x10;
    pub const ALT_RIGHT_ON: u32 = 0x20;
    pub const SHIFT_LEFT_ON: u32 = 0x40;
    pub const SHIFT_RIGHT_ON: u32 = 0x80;
    pub const CTRL_ON: u32 = 0x1000;
    pub const CTRL_LEFT_ON: u32 = 0x2000;
    pub const CTRL_RIGHT_ON: u32 = 0x4000;
    pub const META_ON: u32 = 0x10000;
    pub const META_LEFT_ON: u32 = 0x20000;
    pub const META_RIGHT_ON: u32 = 0x40000;
    pub const CAPS_LOCK_ON: u32 = 0x100000;
    pub const NUM_LOCK_ON: u32 = 0x200000;
    pub const SCROLL_LOCK_ON: u32 = 0x400000;
}
