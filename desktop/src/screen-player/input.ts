// Pointer, wheel and keyboard events on a player's canvas, turned into device input.
//
// Touch mode: the pointer is a finger. Mouse buttons and touch-screen fingers become touches
// (several fingers on a touch screen become several pointers), positions are mapped to video
// pixels, the wheel scrolls at the pointer, right click is Back and middle click is Home (as in
// scrcpy). Printable keys are typed as text (respecting the computer's keyboard layout); other
// keys and shortcuts are sent as Android key events.
//
// Mouse mode: the device has a real HID mouse and keyboard. Clicking the canvas captures the
// pointer (Pointer Lock; Escape gives it back) and relative motion, buttons and the wheel go to
// the HID mouse; every key goes to the HID keyboard by its physical position.

import { toFramePoint, wheelToNotches, type Fit } from "./geometry";
import { androidKeycode, androidMetaState, hidModifierBit, hidUsage, isTextKey } from "./keymap";
import type { InputMessage, InputMode } from "./wire";

export type InputHost = {
  send(m: InputMessage): void;
  /** Current video frame size (what positions are relative to). */
  frameSize(): { width: number; height: number };
  fit(): Fit;
  mode(): InputMode;
  /** Told when pointer capture starts or ends (mouse mode), so the UI can say how to release it. */
  onPointerLock?(locked: boolean): void;
};

export class InputController {
  private readonly el: HTMLCanvasElement;
  private readonly host: InputHost;
  private readonly pointerIds = new Map<number, number>();
  private readonly cleanup: (() => void)[] = [];
  // Mouse mode state.
  private hidButtons = 0;
  private hidPending = { dx: 0, dy: 0 };
  private hidFlush = 0;
  private hidMods = 0;
  private readonly hidKeys: number[] = [];
  private locked = false;

  constructor(el: HTMLCanvasElement, host: InputHost) {
    this.el = el;
    this.host = host;
    if (el.tabIndex < 0) el.tabIndex = 0;
    el.style.touchAction = "none";
    const on = <K extends keyof HTMLElementEventMap>(type: K, fn: (e: HTMLElementEventMap[K]) => void, opts?: AddEventListenerOptions) => {
      el.addEventListener(type, fn as EventListener, opts);
      this.cleanup.push(() => el.removeEventListener(type, fn as EventListener, opts));
    };
    on("pointerdown", (e) => this.pointerDown(e));
    on("pointermove", (e) => this.pointerMove(e));
    on("pointerup", (e) => this.pointerUp(e, "up"));
    on("pointercancel", (e) => this.pointerUp(e, "cancel"));
    on("lostpointercapture", (e) => this.pointerUp(e, "cancel"));
    on("wheel", (e) => this.wheel(e), { passive: false });
    on("contextmenu", (e) => e.preventDefault());
    on("keydown", (e) => this.key(e, true));
    on("keyup", (e) => this.key(e, false));
    on("blur", () => this.releaseAll());
    const lockChange = () => {
      const locked = document.pointerLockElement === this.el;
      if (locked !== this.locked) {
        this.locked = locked;
        if (!locked) this.releaseAll();
        this.host.onPointerLock?.(locked);
      }
    };
    const mouseMove = (e: MouseEvent) => this.lockedMove(e);
    const mouseButton = (e: MouseEvent) => this.hidButtonEvent(e);
    document.addEventListener("pointerlockchange", lockChange);
    document.addEventListener("mousemove", mouseMove);
    document.addEventListener("mousedown", mouseButton);
    document.addEventListener("mouseup", mouseButton);
    this.cleanup.push(() => document.removeEventListener("pointerlockchange", lockChange));
    this.cleanup.push(() => document.removeEventListener("mousemove", mouseMove));
    this.cleanup.push(() => document.removeEventListener("mousedown", mouseButton));
    this.cleanup.push(() => document.removeEventListener("mouseup", mouseButton));
  }

  destroy() {
    this.releaseAll();
    if (document.pointerLockElement === this.el) document.exitPointerLock();
    for (const c of this.cleanup) c();
    this.cleanup.length = 0;
  }

  /** Called when the mode changes: nothing stays pressed across the switch. */
  modeChanged() {
    this.releaseAll();
    if (this.host.mode() === "touch" && document.pointerLockElement === this.el) document.exitPointerLock();
  }

  private point(e: { clientX: number; clientY: number }) {
    const r = this.el.getBoundingClientRect();
    const { width, height } = this.host.frameSize();
    return { ...toFramePoint(e.clientX - r.left, e.clientY - r.top, r.width, r.height, width, height, this.host.fit()), width, height };
  }

  private smallId(pointerId: number): number {
    let id = this.pointerIds.get(pointerId);
    if (id === undefined) {
      const used = new Set(this.pointerIds.values());
      id = 0;
      while (used.has(id)) id++;
      this.pointerIds.set(pointerId, id);
    }
    return id;
  }

  // ---------------------------------------------------------------- touch mode

  private pointerDown(e: PointerEvent) {
    this.el.focus({ preventScroll: true });
    if (this.host.mode() === "mouse") {
      e.preventDefault();
      if (document.pointerLockElement !== this.el) {
        // The click that captures the pointer is not passed on.
        try {
          const r = this.el.requestPointerLock() as unknown;
          if (r instanceof Promise) r.catch(() => this.host.onPointerLock?.(false));
        } catch {
          this.host.onPointerLock?.(false);
        }
      }
      return;
    }
    if (e.pointerType === "mouse" && e.button === 2) {
      e.preventDefault();
      this.host.send({ t: "action", name: "back" });
      return;
    }
    if (e.pointerType === "mouse" && e.button === 1) {
      e.preventDefault();
      this.host.send({ t: "action", name: "home" });
      return;
    }
    if (e.pointerType === "mouse" && e.button !== 0) return;
    const p = this.point(e);
    if (!p.inside || p.width === 0) return;
    e.preventDefault();
    this.el.setPointerCapture(e.pointerId);
    const id = this.smallId(e.pointerId);
    this.host.send({ t: "touch", a: "down", id, x: p.x, y: p.y, w: p.width, h: p.height, p: pressureOf(e) });
  }

  private pointerMove(e: PointerEvent) {
    if (this.host.mode() !== "touch" || !this.pointerIds.has(e.pointerId)) return;
    const p = this.point(e);
    if (p.width === 0) return;
    const id = this.pointerIds.get(e.pointerId)!;
    this.host.send({ t: "touch", a: "move", id, x: p.x, y: p.y, w: p.width, h: p.height, p: pressureOf(e) });
  }

  private pointerUp(e: PointerEvent, a: "up" | "cancel") {
    const id = this.pointerIds.get(e.pointerId);
    if (id === undefined) return;
    this.pointerIds.delete(e.pointerId);
    const p = this.point(e);
    this.host.send({ t: "touch", a, id, x: p.x, y: p.y, w: p.width, h: p.height, p: 0 });
  }

  private wheel(e: WheelEvent) {
    e.preventDefault();
    const n = wheelToNotches(e.deltaX, e.deltaY, e.deltaMode);
    if (n.h === 0 && n.v === 0) return;
    if (this.host.mode() === "mouse") {
      if (this.locked) this.host.send({ t: "hid_scroll", b: this.hidButtons, hs: n.h, vs: n.v });
      return;
    }
    const p = this.point(e);
    if (!p.inside) return;
    this.host.send({ t: "scroll", x: p.x, y: p.y, w: p.width, h: p.height, hs: n.h, vs: n.v });
  }

  // ---------------------------------------------------------------- mouse mode

  private lockedMove(e: MouseEvent) {
    if (!this.locked || this.host.mode() !== "mouse") return;
    const buttons = e.buttons & 0x1f;
    if (buttons !== this.hidButtons) {
      this.flushMotion();
      this.hidButtons = buttons;
      this.host.send({ t: "hid_mouse", b: buttons, dx: e.movementX, dy: e.movementY });
      return;
    }
    // Coalesce motion to one message per animation frame.
    this.hidPending.dx += e.movementX;
    this.hidPending.dy += e.movementY;
    if (!this.hidFlush) this.hidFlush = requestAnimationFrame(() => this.flushMotion());
  }

  private flushMotion() {
    if (this.hidFlush) cancelAnimationFrame(this.hidFlush);
    this.hidFlush = 0;
    const { dx, dy } = this.hidPending;
    if (dx === 0 && dy === 0) return;
    this.hidPending = { dx: 0, dy: 0 };
    this.host.send({ t: "hid_mouse", b: this.hidButtons, dx: Math.round(dx), dy: Math.round(dy) });
  }

  /** Buttons pressed or released while captured arrive as pointer events on the canvas too; the
   * document-level mousemove sees the new state, but a click without motion would not, so the
   * button handlers below send it. */
  private hidButtonEvent(e: PointerEvent | MouseEvent) {
    if (!this.locked || this.host.mode() !== "mouse") return;
    const buttons = e.buttons & 0x1f;
    if (buttons === this.hidButtons) return;
    this.flushMotion();
    this.hidButtons = buttons;
    this.host.send({ t: "hid_mouse", b: buttons, dx: 0, dy: 0 });
  }

  // ---------------------------------------------------------------- keyboard

  private key(e: KeyboardEvent, down: boolean) {
    // Leave the browser's own developer shortcut alone.
    if (e.code === "F12") return;
    if (this.host.mode() === "mouse") {
      e.preventDefault();
      const bit = hidModifierBit(e.code);
      let changed = false;
      if (bit) {
        const mods = down ? this.hidMods | bit : this.hidMods & ~bit;
        changed = mods !== this.hidMods;
        this.hidMods = mods;
      } else {
        const usage = hidUsage(e.code);
        if (usage === undefined) return;
        const at = this.hidKeys.indexOf(usage);
        if (down && at < 0) {
          this.hidKeys.push(usage);
          changed = true;
        } else if (!down && at >= 0) {
          this.hidKeys.splice(at, 1);
          changed = true;
        }
      }
      if (changed) this.host.send({ t: "hid_keys", m: this.hidMods, k: [...this.hidKeys] });
      return;
    }
    if (down && isTextKey(e)) {
      e.preventDefault();
      this.host.send({ t: "text", s: e.key });
      return;
    }
    if (!down && isTextKey(e)) {
      e.preventDefault();
      return;
    }
    const code = androidKeycode(e.code);
    if (code === undefined) return;
    e.preventDefault();
    const meta = androidMetaState({
      shiftKey: e.shiftKey,
      ctrlKey: e.ctrlKey,
      altKey: e.altKey,
      metaKey: e.metaKey,
      capsLock: e.getModifierState?.("CapsLock"),
      numLock: e.getModifierState?.("NumLock"),
    });
    this.host.send({ t: "key", a: down ? "down" : "up", code, repeat: e.repeat ? 1 : 0, meta });
  }

  /** Releases every finger, button and key (focus lost, capture lost, mode switch). */
  releaseAll() {
    const { width, height } = this.host.frameSize();
    for (const id of this.pointerIds.values()) this.host.send({ t: "touch", a: "cancel", id, x: 0, y: 0, w: width, h: height, p: 0 });
    this.pointerIds.clear();
    this.hidPending = { dx: 0, dy: 0 };
    if (this.hidButtons !== 0) {
      this.hidButtons = 0;
      this.host.send({ t: "hid_mouse", b: 0, dx: 0, dy: 0 });
    }
    if (this.hidMods !== 0 || this.hidKeys.length > 0) {
      this.hidMods = 0;
      this.hidKeys.length = 0;
      this.host.send({ t: "hid_keys", m: 0, k: [] });
    }
  }
}

function pressureOf(e: PointerEvent): number {
  // A mouse reports 0.5 while a button is down; a finger acting through a mouse presses fully.
  if (e.pointerType === "mouse") return 1;
  return e.pressure > 0 ? e.pressure : 1;
}
