// Keyboard mapping from the browser's KeyboardEvent.code (the physical key) to what the device
// understands: Android key codes for touch mode (injected key events) and HID usages for mouse
// mode (the HID keyboard on the device). Android: android.view.KeyEvent.KEYCODE_*. HID: USB HID
// Usage Tables, Keyboard/Keypad page (0x07).

const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

function build(): { android: Map<string, number>; hid: Map<string, number> } {
  const android = new Map<string, number>();
  const hid = new Map<string, number>();
  for (let i = 0; i < 26; i++) {
    const code = `Key${letters[i]}`;
    android.set(code, 29 + i); // KEYCODE_A = 29
    hid.set(code, 0x04 + i);
  }
  for (let d = 0; d <= 9; d++) {
    android.set(`Digit${d}`, 7 + d); // KEYCODE_0 = 7
    hid.set(`Digit${d}`, d === 0 ? 0x27 : 0x1d + d); // 1..9 = 0x1e..0x26, 0 = 0x27
    android.set(`Numpad${d}`, 144 + d); // KEYCODE_NUMPAD_0 = 144
    hid.set(`Numpad${d}`, d === 0 ? 0x62 : 0x58 + d); // 1..9 = 0x59..0x61, 0 = 0x62
  }
  for (let f = 1; f <= 12; f++) {
    android.set(`F${f}`, 130 + f); // KEYCODE_F1 = 131
    hid.set(`F${f}`, 0x39 + f); // F1 = 0x3a
  }
  const both: [string, number, number][] = [
    ["Enter", 66, 0x28],
    ["Escape", 111, 0x29],
    ["Backspace", 67, 0x2a],
    ["Tab", 61, 0x2b],
    ["Space", 62, 0x2c],
    ["Minus", 69, 0x2d],
    ["Equal", 70, 0x2e],
    ["BracketLeft", 71, 0x2f],
    ["BracketRight", 72, 0x30],
    ["Backslash", 73, 0x31],
    ["Semicolon", 74, 0x33],
    ["Quote", 75, 0x34],
    ["Backquote", 68, 0x35],
    ["Comma", 55, 0x36],
    ["Period", 56, 0x37],
    ["Slash", 76, 0x38],
    ["CapsLock", 115, 0x39],
    ["PrintScreen", 120, 0x46],
    ["ScrollLock", 116, 0x47],
    ["Pause", 121, 0x48],
    ["Insert", 124, 0x49],
    ["Home", 122, 0x4a],
    ["PageUp", 92, 0x4b],
    ["Delete", 112, 0x4c],
    ["End", 123, 0x4d],
    ["PageDown", 93, 0x4e],
    ["ArrowRight", 22, 0x4f],
    ["ArrowLeft", 21, 0x50],
    ["ArrowDown", 20, 0x51],
    ["ArrowUp", 19, 0x52],
    ["NumLock", 143, 0x53],
    ["NumpadDivide", 154, 0x54],
    ["NumpadMultiply", 155, 0x55],
    ["NumpadSubtract", 156, 0x56],
    ["NumpadAdd", 157, 0x57],
    ["NumpadEnter", 160, 0x58],
    ["NumpadDecimal", 158, 0x63],
    ["IntlBackslash", 73, 0x64],
    ["ContextMenu", 82, 0x65],
  ];
  for (const [code, a, h] of both) {
    android.set(code, a);
    hid.set(code, h);
  }
  // Android only (no HID usage in the boot keyboard's range).
  const androidOnly: [string, number][] = [
    ["ShiftLeft", 59],
    ["ShiftRight", 60],
    ["ControlLeft", 113],
    ["ControlRight", 114],
    ["AltLeft", 57],
    ["AltRight", 58],
    ["MetaLeft", 117],
    ["MetaRight", 118],
    ["NumpadEqual", 161],
    ["NumpadComma", 159],
    ["AudioVolumeUp", 24],
    ["AudioVolumeDown", 25],
    ["AudioVolumeMute", 164],
    ["MediaPlayPause", 85],
    ["MediaStop", 86],
    ["MediaTrackNext", 87],
    ["MediaTrackPrevious", 88],
    ["BrowserBack", 4],
    ["BrowserHome", 3],
  ];
  for (const [code, a] of androidOnly) android.set(code, a);
  return { android, hid };
}

const maps = build();

/** Android key code for a physical key, or undefined. */
export function androidKeycode(code: string): number | undefined {
  return maps.android.get(code);
}

/** HID usage for a physical key (modifiers excluded, see `hidModifierBit`), or undefined. */
export function hidUsage(code: string): number | undefined {
  return maps.hid.get(code);
}

/** The bit of a modifier key in a HID keyboard report's first byte, or 0. */
export function hidModifierBit(code: string): number {
  switch (code) {
    case "ControlLeft":
      return 0x01;
    case "ShiftLeft":
      return 0x02;
    case "AltLeft":
      return 0x04;
    case "MetaLeft":
      return 0x08;
    case "ControlRight":
      return 0x10;
    case "ShiftRight":
      return 0x20;
    case "AltRight":
      return 0x40;
    case "MetaRight":
      return 0x80;
    default:
      return 0;
  }
}

export type ModifierState = {
  shiftKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  capsLock?: boolean;
  numLock?: boolean;
};

/** Android META_* bits for the modifiers held. */
export function androidMetaState(m: ModifierState): number {
  let meta = 0;
  if (m.shiftKey) meta |= 0x01 | 0x40;
  if (m.altKey) meta |= 0x02 | 0x10;
  if (m.ctrlKey) meta |= 0x1000 | 0x2000;
  if (m.metaKey) meta |= 0x10000 | 0x20000;
  if (m.capsLock) meta |= 0x100000;
  if (m.numLock) meta |= 0x200000;
  return meta;
}

/** Whether a key event should be typed as text rather than sent as a key: a printable character
 * without Ctrl, Alt or Meta. Typing the character the computer produced respects its keyboard
 * layout (AZERTY, Arabic, ...) where injecting the physical key would not. AltGr arrives as
 * Ctrl+Alt on Windows and still produces a character, so that combination counts as text. */
export function isTextKey(e: { key: string; ctrlKey: boolean; altKey: boolean; metaKey: boolean }): boolean {
  if ([...e.key].length !== 1) return false;
  const altGr = e.ctrlKey && e.altKey;
  if (e.metaKey) return false;
  if ((e.ctrlKey || e.altKey) && !altGr) return false;
  return true;
}
