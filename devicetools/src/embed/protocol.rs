//! scrcpy's wire formats for the pinned release (v5.0.1): what the server sends on its video,
//! audio and control sockets, and the control messages a client sends back.
//!
//! The protocol is internal to scrcpy and changes between releases; this module matches the
//! server shipped in the pinned bundle and nothing else (the server refuses a client of another
//! version anyway). Sources: scrcpy's `doc/develop.md` ("Protocol"), `app/src/control_msg.c`,
//! `app/src/device_msg.c`, `app/src/demuxer.c` and the server's `Streamer.java`,
//! `DesktopConnection.java` and `ControlMessageReader.java` at tag v5.0.1. Byte layouts were
//! re-implemented from those descriptions; the tests below use the same example values as
//! scrcpy's own serialisation tests, so a mismatch shows up there.
//!
//! Everything is big-endian.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt};

// ------------------------------------------------------------------ codecs

/// Video codecs the server can produce. The id is what the server writes as the first `u32` on
/// the video socket (the codec name in ASCII).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    H264,
    H265,
    Av1,
    Vp8,
    Vp9,
}

impl VideoCodec {
    pub const fn id(self) -> u32 {
        match self {
            VideoCodec::H264 => 0x6832_3634,
            VideoCodec::H265 => 0x6832_3635,
            VideoCodec::Av1 => 0x0061_7631,
            VideoCodec::Vp8 => 0x0076_7038,
            VideoCodec::Vp9 => 0x0076_7039,
        }
    }

    pub fn from_id(id: u32) -> Option<VideoCodec> {
        [VideoCodec::H264, VideoCodec::H265, VideoCodec::Av1, VideoCodec::Vp8, VideoCodec::Vp9].into_iter().find(|c| c.id() == id)
    }

    /// The name the server's `video_codec=` option takes.
    pub const fn name(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::H265 => "h265",
            VideoCodec::Av1 => "av1",
            VideoCodec::Vp8 => "vp8",
            VideoCodec::Vp9 => "vp9",
        }
    }

    /// Whether a configuration packet (SPS/PPS for H.264) has to reach the decoder in front of the
    /// next frame, as scrcpy's own demuxer does for H.264 and H.265.
    pub const fn needs_config_merge(self) -> bool {
        matches!(self, VideoCodec::H264 | VideoCodec::H265)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    Opus,
    Aac,
    Flac,
    Raw,
}

impl AudioCodec {
    pub const fn id(self) -> u32 {
        match self {
            AudioCodec::Opus => 0x6F70_7573,
            AudioCodec::Aac => 0x0061_6163,
            AudioCodec::Flac => 0x666C_6163,
            AudioCodec::Raw => 0x0072_6177,
        }
    }

    pub fn from_id(id: u32) -> Option<AudioCodec> {
        [AudioCodec::Opus, AudioCodec::Aac, AudioCodec::Flac, AudioCodec::Raw].into_iter().find(|c| c.id() == id)
    }

    pub const fn name(self) -> &'static str {
        match self {
            AudioCodec::Opus => "opus",
            AudioCodec::Aac => "aac",
            AudioCodec::Flac => "flac",
            AudioCodec::Raw => "raw",
        }
    }
}

/// What the server wrote where a codec id was expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamStart {
    Codec(u32),
    /// Code 0: the device disabled the stream on purpose (for audio: it could not capture it).
    Disabled,
    /// Code 1: a configuration error on the device; the session cannot go on.
    ConfigError,
}

impl StreamStart {
    pub fn from_u32(v: u32) -> StreamStart {
        match v {
            0 => StreamStart::Disabled,
            1 => StreamStart::ConfigError,
            c => StreamStart::Codec(c),
        }
    }
}

// ------------------------------------------------------------------ video and audio packets

pub const HEADER_SIZE: usize = 12;
/// Length of the device name field the server sends first on the first socket.
pub const DEVICE_NAME_FIELD_LENGTH: usize = 64;

const FLAG_SESSION: u64 = 1 << 63;
const FLAG_CONFIG: u64 = 1 << 62;
const FLAG_KEY_FRAME: u64 = 1 << 61;
const PTS_MASK: u64 = FLAG_KEY_FRAME - 1;

/// Largest media packet accepted. A bigger size means the stream is out of step (or hostile);
/// the reader stops instead of allocating it.
pub const MAX_PACKET_SIZE: u32 = 16 * 1024 * 1024;

/// One 12-byte header from a video or audio socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Header {
    /// A new capture session (video only): sent before the first frame and again whenever the
    /// size changes (rotation, folding, a resized flexible display).
    Session { width: u32, height: u32, client_resized: bool },
    /// A media packet of `size` bytes follows.
    Media { config: bool, key_frame: bool, pts_us: u64, size: u32 },
}

pub fn parse_header(b: &[u8; HEADER_SIZE]) -> Header {
    if b[0] & 0x80 != 0 {
        return Header::Session {
            width: u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
            height: u32::from_be_bytes([b[8], b[9], b[10], b[11]]),
            client_resized: b[3] & 1 != 0,
        };
    }
    let pts_flags = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let size = u32::from_be_bytes([b[8], b[9], b[10], b[11]]);
    let config = pts_flags & FLAG_CONFIG != 0;
    Header::Media { config, key_frame: pts_flags & FLAG_KEY_FRAME != 0, pts_us: if config { 0 } else { pts_flags & PTS_MASK }, size }
}

/// Builds headers the way the server does. Used by the fake server in tests.
pub fn encode_session_header(width: u32, height: u32, client_resized: bool) -> [u8; HEADER_SIZE] {
    let mut b = [0u8; HEADER_SIZE];
    let flags: u32 = (FLAG_SESSION >> 32) as u32 | client_resized as u32;
    b[..4].copy_from_slice(&flags.to_be_bytes());
    b[4..8].copy_from_slice(&width.to_be_bytes());
    b[8..].copy_from_slice(&height.to_be_bytes());
    b
}

pub fn encode_media_header(config: bool, key_frame: bool, pts_us: u64, size: u32) -> [u8; HEADER_SIZE] {
    let mut b = [0u8; HEADER_SIZE];
    let v = if config { FLAG_CONFIG } else { (pts_us & PTS_MASK) | if key_frame { FLAG_KEY_FRAME } else { 0 } };
    b[..8].copy_from_slice(&v.to_be_bytes());
    b[8..].copy_from_slice(&size.to_be_bytes());
    b
}

/// One item read from a media socket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamItem {
    Session { width: u32, height: u32, client_resized: bool },
    Packet { config: bool, key_frame: bool, pts_us: u64, data: Vec<u8> },
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("the stream ended")]
    Eof,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("protocol error: {0}")]
    Protocol(String),
}

fn eof_or_io(e: std::io::Error) -> ReadError {
    if e.kind() == std::io::ErrorKind::UnexpectedEof { ReadError::Eof } else { ReadError::Io(e) }
}

/// Reads one header and, for a media packet, its payload. Session headers are only valid on a
/// video stream; `video` says which kind of stream this is.
pub async fn read_stream_item<R: AsyncRead + Unpin>(r: &mut R, video: bool) -> Result<StreamItem, ReadError> {
    let mut h = [0u8; HEADER_SIZE];
    r.read_exact(&mut h).await.map_err(eof_or_io)?;
    match parse_header(&h) {
        Header::Session { width, height, client_resized } => {
            if !video {
                return Err(ReadError::Protocol("a session header on an audio stream".into()));
            }
            if width == 0 || height == 0 || width > 16384 || height > 16384 {
                return Err(ReadError::Protocol(format!("invalid video size {width}x{height}")));
            }
            Ok(StreamItem::Session { width, height, client_resized })
        }
        Header::Media { config, key_frame, pts_us, size } => {
            if size > MAX_PACKET_SIZE {
                return Err(ReadError::Protocol(format!("packet of {size} bytes is larger than the {MAX_PACKET_SIZE} byte limit")));
            }
            let mut data = vec![0u8; size as usize];
            r.read_exact(&mut data).await.map_err(eof_or_io)?;
            Ok(StreamItem::Packet { config, key_frame, pts_us, data })
        }
    }
}

pub async fn read_u32<R: AsyncRead + Unpin>(r: &mut R) -> Result<u32, ReadError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).await.map_err(eof_or_io)?;
    Ok(u32::from_be_bytes(b))
}

/// The device name from the 64-byte metadata field (NUL padded UTF-8).
pub fn parse_device_name(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

// ------------------------------------------------------------------ device messages

/// Messages the server sends on the control socket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceMessage {
    /// The device clipboard changed (only with clipboard autosync), or the answer to a
    /// `GetClipboard` request.
    Clipboard { text: String },
    /// The device applied a `SetClipboard` with this sequence number.
    AckClipboard { sequence: u64 },
    /// Output report for a UHID device (keyboard LEDs, for example).
    UhidOutput { id: u16, data: Vec<u8> },
}

pub const DEVICE_MSG_MAX_SIZE: usize = 1 << 18;

/// Parses one device message from the front of `buf`. `Ok(None)`: not complete yet.
pub fn parse_device_message(buf: &[u8]) -> Result<Option<(DeviceMessage, usize)>, String> {
    let Some(&t) = buf.first() else { return Ok(None) };
    match t {
        0 => {
            if buf.len() < 5 {
                return Ok(None);
            }
            let len = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]) as usize;
            if len > DEVICE_MSG_MAX_SIZE {
                return Err(format!("clipboard message of {len} bytes is over the limit"));
            }
            if buf.len() < 5 + len {
                return Ok(None);
            }
            let text = String::from_utf8_lossy(&buf[5..5 + len]).into_owned();
            Ok(Some((DeviceMessage::Clipboard { text }, 5 + len)))
        }
        1 => {
            if buf.len() < 9 {
                return Ok(None);
            }
            let mut s = [0u8; 8];
            s.copy_from_slice(&buf[1..9]);
            Ok(Some((DeviceMessage::AckClipboard { sequence: u64::from_be_bytes(s) }, 9)))
        }
        2 => {
            if buf.len() < 5 {
                return Ok(None);
            }
            let id = u16::from_be_bytes([buf[1], buf[2]]);
            let size = u16::from_be_bytes([buf[3], buf[4]]) as usize;
            if buf.len() < 5 + size {
                return Ok(None);
            }
            Ok(Some((DeviceMessage::UhidOutput { id, data: buf[5..5 + size].to_vec() }, 5 + size)))
        }
        other => Err(format!("unknown device message type {other}")),
    }
}

/// Encodes a device message as the server does (for the fake server in tests).
pub fn encode_device_message(m: &DeviceMessage) -> Vec<u8> {
    let mut v = Vec::new();
    match m {
        DeviceMessage::Clipboard { text } => {
            v.push(0);
            v.extend_from_slice(&(text.len() as u32).to_be_bytes());
            v.extend_from_slice(text.as_bytes());
        }
        DeviceMessage::AckClipboard { sequence } => {
            v.push(1);
            v.extend_from_slice(&sequence.to_be_bytes());
        }
        DeviceMessage::UhidOutput { id, data } => {
            v.push(2);
            v.extend_from_slice(&id.to_be_bytes());
            v.extend_from_slice(&(data.len() as u16).to_be_bytes());
            v.extend_from_slice(data);
        }
    }
    v
}

// ------------------------------------------------------------------ control messages

/// Android `KeyEvent` actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyAction {
    Down = 0,
    Up = 1,
}

/// Android `MotionEvent` actions used for injection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionAction {
    Down = 0,
    Up = 1,
    Move = 2,
    Cancel = 3,
    HoverMove = 7,
    HoverEnter = 9,
    HoverExit = 10,
}

/// What `GetClipboard` presses on the device first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopyKey {
    None = 0,
    Copy = 1,
    Cut = 2,
}

/// Pointer ids with a meaning to the server. Any other value is a finger.
pub const POINTER_ID_MOUSE: u64 = u64::MAX; // -1
pub const POINTER_ID_GENERIC_FINGER: u64 = u64::MAX - 1; // -2
pub const POINTER_ID_VIRTUAL_FINGER: u64 = u64::MAX - 2; // -3

/// Android `MotionEvent` button bits.
pub mod buttons {
    pub const PRIMARY: u32 = 1 << 0;
    pub const SECONDARY: u32 = 1 << 1;
    pub const TERTIARY: u32 = 1 << 2;
    pub const BACK: u32 = 1 << 3;
    pub const FORWARD: u32 = 1 << 4;
}

/// A point in the video frame, with the frame size it refers to. The server maps it to the
/// display and **ignores the event if the size is not the current video size** (for example
/// during a rotation), so always send the size of the frame the user is looking at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
    pub frame_width: u16,
    pub frame_height: u16,
}

pub const INJECT_TEXT_MAX_LENGTH: usize = 300;
pub const CLIPBOARD_TEXT_MAX_LENGTH: usize = (1 << 18) - 14;

/// Messages a client sends on the control socket. Message type numbers follow the order of
/// scrcpy's `sc_control_msg_type`.
#[derive(Debug, Clone, PartialEq)]
pub enum ControlMessage {
    InjectKeycode { action: KeyAction, keycode: u32, repeat: u32, metastate: u32 },
    /// Text injected character by character (at most 300 bytes are sent; longer text is cut at a
    /// character boundary).
    InjectText { text: String },
    InjectTouch { action: MotionAction, pointer_id: u64, position: Position, pressure: f32, action_button: u32, buttons: u32 },
    /// Scroll amounts are in the range -16..16 (one wheel notch is about 1).
    InjectScroll { position: Position, hscroll: f32, vscroll: f32, buttons: u32 },
    /// BACK if the screen is on; otherwise turns the screen on (on `Down`).
    BackOrScreenOn { action: KeyAction },
    ExpandNotificationPanel,
    ExpandSettingsPanel,
    CollapsePanels,
    GetClipboard { copy_key: CopyKey },
    SetClipboard { sequence: u64, text: String, paste: bool },
    /// Turns the device's display on or off while the session keeps mirroring it.
    SetDisplayPower { on: bool },
    RotateDevice,
    UhidCreate { id: u16, vendor_id: u16, product_id: u16, name: String, report_desc: Vec<u8> },
    UhidInput { id: u16, data: Vec<u8> },
    UhidDestroy { id: u16 },
    OpenHardKeyboardSettings,
    StartApp { name: String },
    /// Restarts the capture: the server sends a new session header, a configuration packet and a
    /// key frame. The way to get a key frame on demand.
    ResetVideo,
    ResizeDisplay { width: u16, height: u16 },
}

const T_INJECT_KEYCODE: u8 = 0;
const T_INJECT_TEXT: u8 = 1;
const T_INJECT_TOUCH: u8 = 2;
const T_INJECT_SCROLL: u8 = 3;
const T_BACK_OR_SCREEN_ON: u8 = 4;
const T_EXPAND_NOTIFICATION_PANEL: u8 = 5;
const T_EXPAND_SETTINGS_PANEL: u8 = 6;
const T_COLLAPSE_PANELS: u8 = 7;
const T_GET_CLIPBOARD: u8 = 8;
const T_SET_CLIPBOARD: u8 = 9;
const T_SET_DISPLAY_POWER: u8 = 10;
const T_ROTATE_DEVICE: u8 = 11;
const T_UHID_CREATE: u8 = 12;
const T_UHID_INPUT: u8 = 13;
const T_UHID_DESTROY: u8 = 14;
const T_OPEN_HARD_KEYBOARD_SETTINGS: u8 = 15;
const T_START_APP: u8 = 16;
const T_RESET_VIDEO: u8 = 17;
const T_RESIZE_DISPLAY: u8 = 21;

/// `f` in 0..=1 as an unsigned 16-bit fixed-point number (1.0 is 0xffff), as scrcpy does.
pub fn float_to_u16fp(f: f32) -> u16 {
    let f = if f.is_nan() { 0.0 } else { f.clamp(0.0, 1.0) };
    let u = (f * 65536.0) as u32;
    u.min(0xffff) as u16
}

/// `f` in -1..=1 as a signed 16-bit fixed-point number (1.0 is 0x7fff).
pub fn float_to_i16fp(f: f32) -> i16 {
    let f = if f.is_nan() { 0.0 } else { f.clamp(-1.0, 1.0) };
    let i = (f * 32768.0) as i32;
    i.clamp(-0x8000, 0x7fff) as i16
}

/// The longest prefix of `s` that is at most `max` bytes and ends on a character boundary.
pub fn utf8_truncate(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn put_position(v: &mut Vec<u8>, p: &Position) {
    v.extend_from_slice(&p.x.to_be_bytes());
    v.extend_from_slice(&p.y.to_be_bytes());
    v.extend_from_slice(&p.frame_width.to_be_bytes());
    v.extend_from_slice(&p.frame_height.to_be_bytes());
}

fn put_string32(v: &mut Vec<u8>, s: &str, max: usize) {
    let s = utf8_truncate(s, max);
    v.extend_from_slice(&(s.len() as u32).to_be_bytes());
    v.extend_from_slice(s.as_bytes());
}

fn put_string8(v: &mut Vec<u8>, s: &str, max: usize) {
    let s = utf8_truncate(s, max.min(255));
    v.push(s.len() as u8);
    v.extend_from_slice(s.as_bytes());
}

impl ControlMessage {
    /// Appends the serialised message to `v`.
    pub fn encode_into(&self, v: &mut Vec<u8>) {
        match self {
            ControlMessage::InjectKeycode { action, keycode, repeat, metastate } => {
                v.push(T_INJECT_KEYCODE);
                v.push(*action as u8);
                v.extend_from_slice(&keycode.to_be_bytes());
                v.extend_from_slice(&repeat.to_be_bytes());
                v.extend_from_slice(&metastate.to_be_bytes());
            }
            ControlMessage::InjectText { text } => {
                v.push(T_INJECT_TEXT);
                put_string32(v, text, INJECT_TEXT_MAX_LENGTH);
            }
            ControlMessage::InjectTouch { action, pointer_id, position, pressure, action_button, buttons } => {
                v.push(T_INJECT_TOUCH);
                v.push(*action as u8);
                v.extend_from_slice(&pointer_id.to_be_bytes());
                put_position(v, position);
                v.extend_from_slice(&float_to_u16fp(*pressure).to_be_bytes());
                v.extend_from_slice(&action_button.to_be_bytes());
                v.extend_from_slice(&buttons.to_be_bytes());
            }
            ControlMessage::InjectScroll { position, hscroll, vscroll, buttons } => {
                v.push(T_INJECT_SCROLL);
                put_position(v, position);
                v.extend_from_slice(&float_to_i16fp(hscroll / 16.0).to_be_bytes());
                v.extend_from_slice(&float_to_i16fp(vscroll / 16.0).to_be_bytes());
                v.extend_from_slice(&buttons.to_be_bytes());
            }
            ControlMessage::BackOrScreenOn { action } => {
                v.push(T_BACK_OR_SCREEN_ON);
                v.push(*action as u8);
            }
            ControlMessage::ExpandNotificationPanel => v.push(T_EXPAND_NOTIFICATION_PANEL),
            ControlMessage::ExpandSettingsPanel => v.push(T_EXPAND_SETTINGS_PANEL),
            ControlMessage::CollapsePanels => v.push(T_COLLAPSE_PANELS),
            ControlMessage::GetClipboard { copy_key } => {
                v.push(T_GET_CLIPBOARD);
                v.push(*copy_key as u8);
            }
            ControlMessage::SetClipboard { sequence, text, paste } => {
                v.push(T_SET_CLIPBOARD);
                v.extend_from_slice(&sequence.to_be_bytes());
                v.push(*paste as u8);
                put_string32(v, text, CLIPBOARD_TEXT_MAX_LENGTH);
            }
            ControlMessage::SetDisplayPower { on } => {
                v.push(T_SET_DISPLAY_POWER);
                v.push(*on as u8);
            }
            ControlMessage::RotateDevice => v.push(T_ROTATE_DEVICE),
            ControlMessage::UhidCreate { id, vendor_id, product_id, name, report_desc } => {
                v.push(T_UHID_CREATE);
                v.extend_from_slice(&id.to_be_bytes());
                v.extend_from_slice(&vendor_id.to_be_bytes());
                v.extend_from_slice(&product_id.to_be_bytes());
                put_string8(v, name, 127);
                v.extend_from_slice(&(report_desc.len() as u16).to_be_bytes());
                v.extend_from_slice(report_desc);
            }
            ControlMessage::UhidInput { id, data } => {
                v.push(T_UHID_INPUT);
                v.extend_from_slice(&id.to_be_bytes());
                v.extend_from_slice(&(data.len() as u16).to_be_bytes());
                v.extend_from_slice(data);
            }
            ControlMessage::UhidDestroy { id } => {
                v.push(T_UHID_DESTROY);
                v.extend_from_slice(&id.to_be_bytes());
            }
            ControlMessage::OpenHardKeyboardSettings => v.push(T_OPEN_HARD_KEYBOARD_SETTINGS),
            ControlMessage::StartApp { name } => {
                v.push(T_START_APP);
                put_string8(v, name, 255);
            }
            ControlMessage::ResetVideo => v.push(T_RESET_VIDEO),
            ControlMessage::ResizeDisplay { width, height } => {
                v.push(T_RESIZE_DISPLAY);
                v.extend_from_slice(&width.to_be_bytes());
                v.extend_from_slice(&height.to_be_bytes());
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(32);
        self.encode_into(&mut v);
        v
    }

    /// UHID create and destroy must never be dropped under load (later inputs refer to them).
    pub fn droppable(&self) -> bool {
        !matches!(self, ControlMessage::UhidCreate { .. } | ControlMessage::UhidDestroy { .. })
    }
}

/// A decoded control message as the fake server sees it: type and total length. Used by the
/// tests and the fake server to split a byte stream into messages.
pub fn control_message_len(buf: &[u8]) -> Result<Option<usize>, String> {
    let Some(&t) = buf.first() else { return Ok(None) };
    let need = |n: usize| if buf.len() >= n { Ok(Some(n)) } else { Ok(None) };
    let be32 = |at: usize| u32::from_be_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]) as usize;
    let be16 = |at: usize| u16::from_be_bytes([buf[at], buf[at + 1]]) as usize;
    match t {
        T_INJECT_KEYCODE => need(14),
        T_INJECT_TEXT => {
            if buf.len() < 5 { Ok(None) } else { need(5 + be32(1)) }
        }
        T_INJECT_TOUCH => need(32),
        T_INJECT_SCROLL => need(21),
        T_BACK_OR_SCREEN_ON | T_GET_CLIPBOARD | T_SET_DISPLAY_POWER => need(2),
        T_EXPAND_NOTIFICATION_PANEL | T_EXPAND_SETTINGS_PANEL | T_COLLAPSE_PANELS | T_ROTATE_DEVICE | T_OPEN_HARD_KEYBOARD_SETTINGS
        | T_RESET_VIDEO | 19 | 20 => need(1),
        T_SET_CLIPBOARD => {
            if buf.len() < 14 { Ok(None) } else { need(14 + be32(10)) }
        }
        T_UHID_CREATE => {
            if buf.len() < 8 {
                return Ok(None);
            }
            let name_len = buf[7] as usize;
            let at = 8 + name_len;
            if buf.len() < at + 2 { Ok(None) } else { need(at + 2 + be16(at)) }
        }
        T_UHID_INPUT => {
            if buf.len() < 5 { Ok(None) } else { need(5 + be16(3)) }
        }
        T_UHID_DESTROY => need(3),
        T_START_APP => {
            if buf.len() < 2 { Ok(None) } else { need(2 + buf[1] as usize) }
        }
        18 => need(2),
        T_RESIZE_DISPLAY => need(5),
        22 => {
            if buf.len() < 5 { Ok(None) } else { need(5 + be32(1)) }
        }
        other => Err(format!("unknown control message type {other}")),
    }
}

// ------------------------------------------------------------------ HID (mouse mode)

/// UHID device ids, as scrcpy uses them.
pub const HID_ID_KEYBOARD: u16 = 1;
pub const HID_ID_MOUSE: u16 = 2;

/// Report descriptor of a 5-button relative mouse with a wheel and horizontal pan (the HID 1.11
/// specification's example mouse, extended with a wheel and AC Pan as scrcpy does). Input
/// reports are 5 bytes: buttons, x, y, wheel, pan.
pub const HID_MOUSE_REPORT_DESC: &[u8] = &[
    0x05, 0x01, // Usage Page (Generic Desktop)
    0x09, 0x02, // Usage (Mouse)
    0xA1, 0x01, // Collection (Application)
    0x09, 0x01, //   Usage (Pointer)
    0xA1, 0x00, //   Collection (Physical)
    0x05, 0x09, //     Usage Page (Buttons)
    0x19, 0x01, //     Usage Minimum (1)
    0x29, 0x05, //     Usage Maximum (5)
    0x15, 0x00, //     Logical Minimum (0)
    0x25, 0x01, //     Logical Maximum (1)
    0x95, 0x05, //     Report Count (5)
    0x75, 0x01, //     Report Size (1)
    0x81, 0x02, //     Input (Data, Variable, Absolute): 5 button bits
    0x95, 0x01, //     Report Count (1)
    0x75, 0x03, //     Report Size (3)
    0x81, 0x01, //     Input (Constant): 3 bits padding
    0x05, 0x01, //     Usage Page (Generic Desktop)
    0x09, 0x30, //     Usage (X)
    0x09, 0x31, //     Usage (Y)
    0x09, 0x38, //     Usage (Wheel)
    0x15, 0x81, //     Logical Minimum (-127)
    0x25, 0x7F, //     Logical Maximum (127)
    0x75, 0x08, //     Report Size (8)
    0x95, 0x03, //     Report Count (3)
    0x81, 0x06, //     Input (Data, Variable, Relative): X, Y, Wheel
    0x05, 0x0C, //     Usage Page (Consumer)
    0x0A, 0x38, 0x02, // Usage (AC Pan)
    0x15, 0x81, //     Logical Minimum (-127)
    0x25, 0x7F, //     Logical Maximum (127)
    0x75, 0x08, //     Report Size (8)
    0x95, 0x01, //     Report Count (1)
    0x81, 0x06, //     Input (Data, Variable, Relative): AC Pan
    0xC0, //   End Collection
    0xC0, // End Collection
];

/// Number of key usages the keyboard descriptor declares (0x00..=0x65).
pub const HID_KEYBOARD_KEYS: u8 = 0x66;

/// Report descriptor of a boot-protocol keyboard: modifier byte, reserved byte, 6 keys; 5 LED
/// output bits.
pub const HID_KEYBOARD_REPORT_DESC: &[u8] = &[
    0x05, 0x01, // Usage Page (Generic Desktop)
    0x09, 0x06, // Usage (Keyboard)
    0xA1, 0x01, // Collection (Application)
    0x05, 0x07, //   Usage Page (Key Codes)
    0x19, 0xE0, //   Usage Minimum (224)
    0x29, 0xE7, //   Usage Maximum (231)
    0x15, 0x00, //   Logical Minimum (0)
    0x25, 0x01, //   Logical Maximum (1)
    0x75, 0x01, //   Report Size (1)
    0x95, 0x08, //   Report Count (8)
    0x81, 0x02, //   Input (Data, Variable, Absolute): modifiers
    0x75, 0x08, //   Report Size (8)
    0x95, 0x01, //   Report Count (1)
    0x81, 0x01, //   Input (Constant): reserved
    0x05, 0x08, //   Usage Page (LEDs)
    0x19, 0x01, //   Usage Minimum (1)
    0x29, 0x05, //   Usage Maximum (5)
    0x75, 0x01, //   Report Size (1)
    0x95, 0x05, //   Report Count (5)
    0x91, 0x02, //   Output (Data, Variable, Absolute): LEDs
    0x75, 0x03, //   Report Size (3)
    0x95, 0x01, //   Report Count (1)
    0x91, 0x01, //   Output (Constant): padding
    0x05, 0x07, //   Usage Page (Key Codes)
    0x19, 0x00, //   Usage Minimum (0)
    0x29, HID_KEYBOARD_KEYS - 1, // Usage Maximum (101)
    0x15, 0x00, //   Logical Minimum (0)
    0x25, HID_KEYBOARD_KEYS - 1, // Logical Maximum (101)
    0x75, 0x08, //   Report Size (8)
    0x95, 0x06, //   Report Count (6)
    0x81, 0x00, //   Input (Data, Array): keys
    0xC0, // End Collection
];

/// Mouse button bits in a HID mouse report.
pub mod hid_buttons {
    pub const LEFT: u8 = 1 << 0;
    pub const RIGHT: u8 = 1 << 1;
    pub const MIDDLE: u8 = 1 << 2;
    pub const BACK: u8 = 1 << 3;
    pub const FORWARD: u8 = 1 << 4;
}

/// One HID mouse input report. Motion beyond ±127 has to be split over several reports
/// ([`hid_mouse_reports`] does that).
pub fn hid_mouse_report(buttons: u8, dx: i8, dy: i8, wheel: i8, pan: i8) -> [u8; 5] {
    [buttons & 0x1f, dx as u8, dy as u8, wheel as u8, pan as u8]
}

/// Reports for a relative motion of any size, each step at most ±127 on each axis.
pub fn hid_mouse_reports(buttons: u8, mut dx: i32, mut dy: i32) -> Vec<[u8; 5]> {
    let mut out = Vec::new();
    loop {
        let sx = dx.clamp(-127, 127);
        let sy = dy.clamp(-127, 127);
        out.push(hid_mouse_report(buttons, sx as i8, sy as i8, 0, 0));
        dx -= sx;
        dy -= sy;
        if dx == 0 && dy == 0 {
            break;
        }
    }
    out
}

/// Modifier bits of a HID keyboard report.
pub mod hid_mods {
    pub const LEFT_CTRL: u8 = 1 << 0;
    pub const LEFT_SHIFT: u8 = 1 << 1;
    pub const LEFT_ALT: u8 = 1 << 2;
    pub const LEFT_GUI: u8 = 1 << 3;
    pub const RIGHT_CTRL: u8 = 1 << 4;
    pub const RIGHT_SHIFT: u8 = 1 << 5;
    pub const RIGHT_ALT: u8 = 1 << 6;
    pub const RIGHT_GUI: u8 = 1 << 7;
}

/// A HID keyboard input report: modifiers and up to six pressed key usages (more than six is
/// reported as "roll over", usage 0x01 in every slot, as the HID specification says). Usages
/// outside the declared range are left out.
pub fn hid_keyboard_report(modifiers: u8, keys: &[u8]) -> [u8; 8] {
    let mut r = [0u8; 8];
    r[0] = modifiers;
    let keys: Vec<u8> = keys.iter().copied().filter(|k| *k > 0x03 && *k < HID_KEYBOARD_KEYS).collect();
    if keys.len() > 6 {
        r[2..].fill(0x01);
    } else {
        r[2..2 + keys.len()].copy_from_slice(&keys);
    }
    r
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(x: i32, y: i32) -> Position {
        Position { x, y, frame_width: 1080, frame_height: 1920 }
    }

    #[test]
    fn codec_ids_are_the_ascii_names() {
        assert_eq!(VideoCodec::H264.id().to_be_bytes(), *b"h264");
        assert_eq!(VideoCodec::H265.id().to_be_bytes(), *b"h265");
        assert_eq!(VideoCodec::Av1.id().to_be_bytes(), *b"\0av1");
        assert_eq!(AudioCodec::Opus.id().to_be_bytes(), *b"opus");
        assert_eq!(AudioCodec::Raw.id().to_be_bytes(), *b"\0raw");
        assert_eq!(VideoCodec::from_id(u32::from_be_bytes(*b"vp9\0")), None);
        assert_eq!(VideoCodec::from_id(u32::from_be_bytes(*b"\0vp9")), Some(VideoCodec::Vp9));
        assert_eq!(StreamStart::from_u32(0), StreamStart::Disabled);
        assert_eq!(StreamStart::from_u32(1), StreamStart::ConfigError);
    }

    #[test]
    fn session_header_round_trip_and_layout() {
        let h = encode_session_header(1080, 2400, false);
        assert_eq!(h, [0x80, 0, 0, 0, 0, 0, 0x04, 0x38, 0, 0, 0x09, 0x60]);
        assert_eq!(parse_header(&h), Header::Session { width: 1080, height: 2400, client_resized: false });
        let r = encode_session_header(800, 600, true);
        assert_eq!(r[3], 1);
        assert_eq!(parse_header(&r), Header::Session { width: 800, height: 600, client_resized: true });
    }

    #[test]
    fn media_header_flags_and_pts() {
        let k = encode_media_header(false, true, 123_456_789, 4242);
        // 0 C K then 61 bits of pts
        assert_eq!(k[0] & 0xE0, 0x20);
        assert_eq!(parse_header(&k), Header::Media { config: false, key_frame: true, pts_us: 123_456_789, size: 4242 });
        let c = encode_media_header(true, false, 999, 30);
        assert_eq!(c[0], 0x40);
        assert_eq!(parse_header(&c), Header::Media { config: true, key_frame: false, pts_us: 0, size: 30 });
        let d = encode_media_header(false, false, (1u64 << 61) - 1, 1);
        assert_eq!(parse_header(&d), Header::Media { config: false, key_frame: false, pts_us: (1u64 << 61) - 1, size: 1 });
    }

    #[tokio::test]
    async fn reads_a_stream_of_items_across_any_split() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&encode_session_header(720, 1600, false));
        bytes.extend_from_slice(&encode_media_header(true, false, 0, 3));
        bytes.extend_from_slice(&[1, 2, 3]);
        bytes.extend_from_slice(&encode_media_header(false, true, 16_666, 4));
        bytes.extend_from_slice(&[9, 9, 9, 9]);
        let mut r: &[u8] = &bytes;
        assert_eq!(read_stream_item(&mut r, true).await.unwrap(), StreamItem::Session { width: 720, height: 1600, client_resized: false });
        assert_eq!(read_stream_item(&mut r, true).await.unwrap(), StreamItem::Packet { config: true, key_frame: false, pts_us: 0, data: vec![1, 2, 3] });
        assert_eq!(read_stream_item(&mut r, true).await.unwrap(), StreamItem::Packet { config: false, key_frame: true, pts_us: 16_666, data: vec![9; 4] });
        assert!(matches!(read_stream_item(&mut r, true).await, Err(ReadError::Eof)));
        // A cut in the middle of a payload is an end of stream, not a short packet.
        let mut cut: &[u8] = &bytes[..bytes.len() - 2];
        for _ in 0..2 {
            read_stream_item(&mut cut, true).await.unwrap();
        }
        assert!(matches!(read_stream_item(&mut cut, true).await, Err(ReadError::Eof)));
    }

    #[tokio::test]
    async fn rejects_nonsense() {
        let big = encode_media_header(false, false, 0, MAX_PACKET_SIZE + 1);
        let mut r: &[u8] = &big;
        assert!(matches!(read_stream_item(&mut r, true).await, Err(ReadError::Protocol(_))));
        let zero = encode_session_header(0, 100, false);
        let mut r: &[u8] = &zero;
        assert!(matches!(read_stream_item(&mut r, true).await, Err(ReadError::Protocol(_))));
        let s = encode_session_header(10, 10, false);
        let mut r: &[u8] = &s;
        assert!(matches!(read_stream_item(&mut r, false).await, Err(ReadError::Protocol(_))));
    }

    #[test]
    fn device_name_field() {
        let mut f = [0u8; DEVICE_NAME_FIELD_LENGTH];
        f[..9].copy_from_slice(b"Test \xC3\xA9 X");
        assert_eq!(parse_device_name(&f), "Test é X");
        assert_eq!(parse_device_name(&[b'a'; 64]), "a".repeat(64));
    }

    #[test]
    fn device_messages_parse_incrementally() {
        let msgs = [
            DeviceMessage::Clipboard { text: "héllo".into() },
            DeviceMessage::AckClipboard { sequence: 0x0102_0304_0506_0708 },
            DeviceMessage::UhidOutput { id: 1, data: vec![0x02] },
            DeviceMessage::Clipboard { text: String::new() },
        ];
        let mut stream = Vec::new();
        for m in &msgs {
            stream.extend(encode_device_message(m));
        }
        // Byte layouts as in scrcpy's device-message tests.
        assert_eq!(&encode_device_message(&msgs[1])[..], &[1, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&encode_device_message(&DeviceMessage::Clipboard { text: "ab".into() })[..], &[0, 0, 0, 0, 2, b'a', b'b']);
        // Feed one byte at a time.
        let mut buf = Vec::new();
        let mut got = Vec::new();
        for b in stream {
            buf.push(b);
            while let Some((m, n)) = parse_device_message(&buf).unwrap() {
                got.push(m);
                buf.drain(..n);
            }
        }
        assert_eq!(got, msgs);
        assert!(parse_device_message(&[7]).is_err());
    }

    #[test]
    fn keycode_matches_scrcpys_test() {
        // AKEY_EVENT_ACTION_UP, AKEYCODE_ENTER, repeat 5, AMETA_SHIFT_ON | AMETA_SHIFT_LEFT_ON
        let m = ControlMessage::InjectKeycode { action: KeyAction::Up, keycode: 66, repeat: 5, metastate: 0x41 };
        assert_eq!(m.to_bytes(), vec![0, 1, 0, 0, 0, 0x42, 0, 0, 0, 5, 0, 0, 0, 0x41]);
    }

    #[test]
    fn text_matches_scrcpys_test_and_truncates_on_a_char_boundary() {
        let m = ControlMessage::InjectText { text: "hello, world!".into() };
        let mut want = vec![1, 0, 0, 0, 0x0d];
        want.extend_from_slice(b"hello, world!");
        assert_eq!(m.to_bytes(), want);
        let long = ControlMessage::InjectText { text: "a".repeat(400) };
        let b = long.to_bytes();
        assert_eq!(b.len(), 5 + 300);
        assert_eq!(&b[1..5], &[0, 0, 1, 0x2c]);
        // 299 'a' then a two-byte char: the char does not fit, so 299 bytes are sent.
        let edge = ControlMessage::InjectText { text: format!("{}é", "a".repeat(299)) };
        assert_eq!(edge.to_bytes().len(), 5 + 299);
    }

    #[test]
    fn touch_matches_scrcpys_test() {
        let m = ControlMessage::InjectTouch {
            action: MotionAction::Down,
            pointer_id: 0x1234_5678_8765_4321,
            position: pos(100, 200),
            pressure: 1.0,
            action_button: buttons::PRIMARY,
            buttons: buttons::PRIMARY,
        };
        assert_eq!(
            m.to_bytes(),
            vec![
                2, 0, 0x12, 0x34, 0x56, 0x78, 0x87, 0x65, 0x43, 0x21, 0, 0, 0, 0x64, 0, 0, 0, 0xc8, 0x04, 0x38, 0x07, 0x80, 0xff, 0xff, 0, 0,
                0, 1, 0, 0, 0, 1
            ]
        );
        let mouse = ControlMessage::InjectTouch {
            action: MotionAction::HoverMove,
            pointer_id: POINTER_ID_MOUSE,
            position: pos(-5, 7),
            pressure: 0.0,
            action_button: 0,
            buttons: 0,
        }
        .to_bytes();
        assert_eq!(mouse[1], 7);
        assert_eq!(&mouse[2..10], &[0xff; 8]);
        assert_eq!(&mouse[10..14], &(-5i32).to_be_bytes());
        assert_eq!(&mouse[22..24], &[0, 0]);
    }

    #[test]
    fn scroll_matches_scrcpys_test() {
        let m = ControlMessage::InjectScroll { position: pos(260, 1026), hscroll: 16.0, vscroll: -16.0, buttons: 1 };
        assert_eq!(m.to_bytes(), vec![3, 0, 0, 0x01, 0x04, 0, 0, 0x04, 0x02, 0x04, 0x38, 0x07, 0x80, 0x7F, 0xFF, 0x80, 0x00, 0, 0, 0, 1]);
        // Out of range values are clamped rather than wrapped.
        let c = ControlMessage::InjectScroll { position: pos(0, 0), hscroll: 100.0, vscroll: -100.0, buttons: 0 }.to_bytes();
        assert_eq!(&c[13..17], &[0x7F, 0xFF, 0x80, 0x00]);
    }

    #[test]
    fn small_messages() {
        assert_eq!(ControlMessage::BackOrScreenOn { action: KeyAction::Up }.to_bytes(), vec![4, 1]);
        assert_eq!(ControlMessage::ExpandNotificationPanel.to_bytes(), vec![5]);
        assert_eq!(ControlMessage::ExpandSettingsPanel.to_bytes(), vec![6]);
        assert_eq!(ControlMessage::CollapsePanels.to_bytes(), vec![7]);
        assert_eq!(ControlMessage::GetClipboard { copy_key: CopyKey::Copy }.to_bytes(), vec![8, 1]);
        assert_eq!(ControlMessage::SetDisplayPower { on: true }.to_bytes(), vec![10, 1]);
        assert_eq!(ControlMessage::SetDisplayPower { on: false }.to_bytes(), vec![10, 0]);
        assert_eq!(ControlMessage::RotateDevice.to_bytes(), vec![11]);
        assert_eq!(ControlMessage::UhidDestroy { id: 2 }.to_bytes(), vec![14, 0, 2]);
        assert_eq!(ControlMessage::OpenHardKeyboardSettings.to_bytes(), vec![15]);
        assert_eq!(ControlMessage::ResetVideo.to_bytes(), vec![17]);
        assert_eq!(ControlMessage::ResizeDisplay { width: 0x0102, height: 0x0304 }.to_bytes(), vec![21, 1, 2, 3, 4]);
        let mut sa = vec![16, 3];
        sa.extend_from_slice(b"a.b");
        assert_eq!(ControlMessage::StartApp { name: "a.b".into() }.to_bytes(), sa);
    }

    #[test]
    fn set_clipboard_matches_scrcpys_test() {
        let m = ControlMessage::SetClipboard { sequence: 0x0102_0304_0506_0708, text: "hello, world!".into(), paste: true };
        let mut want = vec![9, 1, 2, 3, 4, 5, 6, 7, 8, 1, 0, 0, 0, 0x0d];
        want.extend_from_slice(b"hello, world!");
        assert_eq!(m.to_bytes(), want);
    }

    #[test]
    fn uhid_messages_match_scrcpys_tests() {
        let c = ControlMessage::UhidCreate { id: 42, vendor_id: 0x1234, product_id: 0x5678, name: "ABC".into(), report_desc: vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11] };
        assert_eq!(c.to_bytes(), vec![12, 0, 42, 0x12, 0x34, 0x56, 0x78, 3, b'A', b'B', b'C', 0, 11, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
        let i = ControlMessage::UhidInput { id: 42, data: vec![1, 2, 3, 4, 5] };
        assert_eq!(i.to_bytes(), vec![13, 0, 42, 0, 5, 1, 2, 3, 4, 5]);
        assert!(!c.droppable());
        assert!(!ControlMessage::UhidDestroy { id: 1 }.droppable());
        assert!(i.droppable());
    }

    #[test]
    fn control_message_lengths_split_a_stream() {
        let msgs = vec![
            ControlMessage::InjectKeycode { action: KeyAction::Down, keycode: 24, repeat: 0, metastate: 0 },
            ControlMessage::InjectText { text: "xyz".into() },
            ControlMessage::InjectTouch { action: MotionAction::Move, pointer_id: 3, position: pos(1, 2), pressure: 0.5, action_button: 0, buttons: 0 },
            ControlMessage::InjectScroll { position: pos(1, 2), hscroll: 0.0, vscroll: 1.0, buttons: 0 },
            ControlMessage::SetClipboard { sequence: 7, text: "clip".into(), paste: false },
            ControlMessage::UhidCreate { id: HID_ID_MOUSE, vendor_id: 0, product_id: 0, name: String::new(), report_desc: HID_MOUSE_REPORT_DESC.to_vec() },
            ControlMessage::UhidInput { id: HID_ID_MOUSE, data: hid_mouse_report(1, 5, -4, 0, 0).to_vec() },
            ControlMessage::StartApp { name: "x".into() },
            ControlMessage::ResetVideo,
        ];
        let mut stream = Vec::new();
        for m in &msgs {
            m.encode_into(&mut stream);
        }
        let mut n = 0;
        let mut at = 0;
        while at < stream.len() {
            let len = control_message_len(&stream[at..]).unwrap().unwrap();
            assert_eq!(&stream[at..at + len], &msgs[n].to_bytes()[..]);
            at += len;
            n += 1;
        }
        assert_eq!(n, msgs.len());
        assert_eq!(control_message_len(&stream[..3]).unwrap(), None);
    }

    #[test]
    fn fixed_point_conversions() {
        assert_eq!(float_to_u16fp(0.0), 0);
        assert_eq!(float_to_u16fp(0.5), 0x8000);
        assert_eq!(float_to_u16fp(1.0), 0xffff);
        assert_eq!(float_to_u16fp(7.0), 0xffff);
        assert_eq!(float_to_u16fp(f32::NAN), 0);
        assert_eq!(float_to_i16fp(1.0), 0x7fff);
        assert_eq!(float_to_i16fp(-1.0), -0x8000);
        assert_eq!(float_to_i16fp(0.5), 0x4000);
    }

    #[test]
    fn hid_reports() {
        // The example from scrcpy's documentation: x=5, y=-4, left button.
        assert_eq!(hid_mouse_report(hid_buttons::LEFT, 5, -4, 0, 0), [0x01, 0x05, 0xFC, 0x00, 0x00]);
        let steps = hid_mouse_reports(0, 300, -10);
        assert_eq!(steps.len(), 3);
        let sum: i32 = steps.iter().map(|r| r[1] as i8 as i32).sum();
        assert_eq!(sum, 300);
        let sumy: i32 = steps.iter().map(|r| r[2] as i8 as i32).sum();
        assert_eq!(sumy, -10);
        assert_eq!(hid_mouse_reports(0, 0, 0).len(), 1);
        assert_eq!(hid_keyboard_report(hid_mods::LEFT_SHIFT, &[0x04, 0x05]), [0x02, 0, 0x04, 0x05, 0, 0, 0, 0]);
        assert_eq!(hid_keyboard_report(0, &[4, 5, 6, 7, 8, 9, 10]), [0, 0, 1, 1, 1, 1, 1, 1]);
        // Out-of-range usages are dropped.
        assert_eq!(hid_keyboard_report(0, &[0x04, 0xE0, 0x70]), [0, 0, 0x04, 0, 0, 0, 0, 0]);
        assert_eq!(HID_MOUSE_REPORT_DESC.len(), 67);
        assert_eq!(*HID_KEYBOARD_REPORT_DESC.last().unwrap(), 0xC0);
    }
}
