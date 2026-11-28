import { describe, expect, it } from "vitest";
import { fitRect, toFramePoint, wheelToNotches } from "./geometry";
import { androidKeycode, androidMetaState, hidModifierBit, hidUsage, isTextKey } from "./keymap";
import { encodeFrame, Kind, parseFrame } from "./wire";

describe("geometry", () => {
  it("letterboxes a portrait phone in a landscape box", () => {
    expect(fitRect(1000, 500, 1080, 2400)).toEqual({ x: 387.5, y: 0, w: 225, h: 500 });
    const cover = fitRect(1000, 500, 1080, 2400, "cover");
    expect(cover.w).toBe(1000);
    expect(cover.y).toBeLessThan(0);
  });

  it("maps pointer positions to video pixels in both orientations", () => {
    // Portrait video 1080x2400 in a 400x800 box: 360x800 picture, 20 px bars left and right.
    expect(toFramePoint(20, 0, 400, 800, 1080, 2400)).toEqual({ x: 0, y: 0, inside: true });
    expect(toFramePoint(200, 400, 400, 800, 1080, 2400)).toEqual({ x: 540, y: 1200, inside: true });
    expect(toFramePoint(379.9, 799.9, 400, 800, 1080, 2400)).toEqual({ x: 1079, y: 2399, inside: true });
    // In the bar: outside, clamped to the edge.
    expect(toFramePoint(5, 400, 400, 800, 1080, 2400)).toEqual({ x: 0, y: 1200, inside: false });
    // After a rotation the frame is landscape: same box, new mapping.
    const p = toFramePoint(200, 400, 400, 800, 2400, 1080);
    expect(p).toEqual({ x: 1200, y: 540, inside: true });
    expect(toFramePoint(200, 100, 400, 800, 2400, 1080).inside).toBe(false);
  });

  it("does not divide by zero before the first frame", () => {
    expect(toFramePoint(10, 10, 400, 800, 0, 0)).toEqual({ x: 0, y: 0, inside: false });
  });

  it("turns wheel deltas into notches with Android's signs", () => {
    expect(wheelToNotches(0, 100, 0)).toEqual({ h: 0, v: -1 }); // scrolling down
    expect(wheelToNotches(0, -3, 1)).toEqual({ h: 0, v: 1 }); // three lines up
    expect(wheelToNotches(200, 0, 0)).toEqual({ h: 2, v: 0 });
    expect(wheelToNotches(0, 100000, 0).v).toBe(-16);
  });
});

describe("keyboard", () => {
  it("maps physical keys to Android key codes and HID usages", () => {
    expect(androidKeycode("KeyA")).toBe(29);
    expect(androidKeycode("KeyZ")).toBe(54);
    expect(androidKeycode("Digit0")).toBe(7);
    expect(androidKeycode("Enter")).toBe(66);
    expect(androidKeycode("Backspace")).toBe(67);
    expect(androidKeycode("ArrowUp")).toBe(19);
    expect(androidKeycode("F12")).toBe(142);
    expect(hidUsage("KeyA")).toBe(0x04);
    expect(hidUsage("Digit1")).toBe(0x1e);
    expect(hidUsage("Digit0")).toBe(0x27);
    expect(hidUsage("Enter")).toBe(0x28);
    expect(hidUsage("ArrowUp")).toBe(0x52);
    expect(hidUsage("Numpad0")).toBe(0x62);
    expect(hidUsage("ContextMenu")).toBe(0x65);
    expect(hidUsage("ShiftLeft")).toBeUndefined();
    expect(hidModifierBit("ShiftLeft")).toBe(0x02);
    expect(hidModifierBit("MetaRight")).toBe(0x80);
    expect(hidModifierBit("KeyA")).toBe(0);
  });

  it("builds Android meta state", () => {
    expect(androidMetaState({ shiftKey: true, ctrlKey: false, altKey: false, metaKey: false })).toBe(0x41);
    expect(androidMetaState({ shiftKey: false, ctrlKey: true, altKey: false, metaKey: false, capsLock: true })).toBe(0x103000);
  });

  it("types printable characters as text, shortcuts as keys", () => {
    expect(isTextKey({ key: "a", ctrlKey: false, altKey: false, metaKey: false })).toBe(true);
    expect(isTextKey({ key: "é", ctrlKey: false, altKey: false, metaKey: false })).toBe(true);
    expect(isTextKey({ key: "€", ctrlKey: true, altKey: true, metaKey: false })).toBe(true); // AltGr
    expect(isTextKey({ key: "c", ctrlKey: true, altKey: false, metaKey: false })).toBe(false);
    expect(isTextKey({ key: "Enter", ctrlKey: false, altKey: false, metaKey: false })).toBe(false);
    expect(isTextKey({ key: "😀", ctrlKey: false, altKey: false, metaKey: false })).toBe(true);
  });
});

describe("wire", () => {
  it("parses what the shell sends", () => {
    const s = parseFrame(encodeFrame({ kind: Kind.Session, width: 1080, height: 2400, clientResized: false, shellReceivedMs: 5 }));
    expect(s).toEqual({ kind: Kind.Session, width: 1080, height: 2400, clientResized: false, shellReceivedMs: 5 });
    const k = parseFrame(encodeFrame({ kind: Kind.Key, seq: 9, ptsUs: 16666, shellReceivedMs: 1.7e12, shellSentMs: 1.7e12 + 1, data: new Uint8Array([0, 0, 0, 1, 0x65]) }));
    expect(k?.kind).toBe(Kind.Key);
    if (k && k.kind !== Kind.Session) {
      expect(k.seq).toBe(9);
      expect(k.ptsUs).toBe(16666);
      expect([...k.data]).toEqual([0, 0, 0, 1, 0x65]);
    }
    expect(parseFrame(new ArrayBuffer(8))).toBeNull();
    const bad = new ArrayBuffer(32);
    new DataView(bad).setUint8(0, 99);
    expect(parseFrame(bad)).toBeNull();
  });

  it("matches the shell's byte layout", () => {
    // Bytes as src-tauri/src/screen/live.rs `encode_packet` writes them (see its test).
    const buf = new Uint8Array(37);
    const v = new DataView(buf.buffer);
    v.setUint8(0, 3);
    v.setUint32(4, 7, true);
    v.setFloat64(8, 33333, true);
    v.setFloat64(16, 1.5e12, true);
    buf.set([0, 0, 0, 1, 0x65], 32);
    const f = parseFrame(buf.buffer);
    expect(f && f.kind === Kind.Key && f.seq === 7 && f.ptsUs === 33333 && f.shellReceivedMs === 1.5e12).toBe(true);
  });
});
