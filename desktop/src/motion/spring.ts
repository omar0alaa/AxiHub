/**
 * The Tabletop motion kit (design/tabletop/DESIGN.md, section 9): springs that keep their velocity when
 * retargeted, so every motion can be interrupted and reversed from where it is; FLIP for shared-element
 * flights; and the reduced-motion switch. One requestAnimationFrame loop drives every running spring.
 * Only transform and opacity are written, so motion stays on the compositor.
 *
 * Presets (stiffness / damping / mass), the same numbers as the design and the prototype:
 *   snappy 520/40/1  crisp, about 220 ms, no overshoot: the segmented thumb, exits, menus
 *   smooth 260/30/1  about 380 ms, settles flat: hover lift, parts entering, the wake, dialogs
 *   bouncy 380/22/1  one small overshoot: toasts, new notifications, pairing digits, landings
 *   gentle 140/22/1  about 600 ms: picking a device up and putting it down
 *   drag   900/55/0.6 follows the pointer with a hint of lag
 */

export type SpringPreset = "snappy" | "smooth" | "bouncy" | "gentle" | "drag";

export interface SpringParams {
  stiffness: number;
  damping: number;
  mass: number;
}

export const PRESETS: Record<SpringPreset, SpringParams> = {
  snappy: { stiffness: 520, damping: 40, mass: 1 },
  smooth: { stiffness: 260, damping: 30, mass: 1 },
  bouncy: { stiffness: 380, damping: 22, mass: 1 },
  gentle: { stiffness: 140, damping: 22, mass: 1 },
  drag: { stiffness: 900, damping: 55, mass: 0.6 },
};

export type SpringOptions = Partial<SpringParams> & { preset?: SpringPreset };

// ---------------------------------------------------------------- reduced motion

const mq = typeof window !== "undefined" && window.matchMedia ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;

/** True when the system asks for less motion, or Settings › Appearance does (`<html data-motion="reduced">`). */
export function reducedMotion(): boolean {
  if (mq?.matches) return true;
  return typeof document !== "undefined" && document.documentElement.dataset.motion === "reduced";
}

// ---------------------------------------------------------------- the loop

interface Steppable {
  step(dt: number): void;
}

const active = new Set<Steppable>();
let raf = 0;
let last = 0;

/** For reviewing motion frame by frame: `window.__axiMotionScale = 6` plays every spring six times slower. */
function timeScale(): number {
  const s = typeof window !== "undefined" ? (window as unknown as { __axiMotionScale?: number }).__axiMotionScale : undefined;
  return typeof s === "number" && s > 0 ? s : 1;
}

function tick(t: number) {
  const dt = Math.min(0.032, last ? (t - last) / 1000 : 0.016) / timeScale();
  last = t;
  for (const s of [...active]) s.step(dt);
  if (active.size) raf = requestAnimationFrame(tick);
  else {
    raf = 0;
    last = 0;
  }
}

function schedule(s: Steppable) {
  active.add(s);
  if (!raf) raf = requestAnimationFrame(tick);
}

// ---------------------------------------------------------------- one spring

export class Spring implements Steppable {
  value: number;
  target: number;
  velocity = 0;
  stiffness = 260;
  damping = 30;
  mass = 1;
  private span = 1;
  onUpdate: ((v: number) => void) | null;
  onRest: ((v: number) => void) | null;

  constructor(value = 0, opts: SpringOptions & { onUpdate?: (v: number) => void; onRest?: (v: number) => void } = {}) {
    this.value = value;
    this.target = value;
    this.set(opts);
    this.onUpdate = opts.onUpdate ?? null;
    this.onRest = opts.onRest ?? null;
  }

  set(opts: SpringOptions): this {
    const p = opts.preset ? PRESETS[opts.preset] : null;
    this.stiffness = opts.stiffness ?? p?.stiffness ?? this.stiffness;
    this.damping = opts.damping ?? p?.damping ?? this.damping;
    this.mass = opts.mass ?? p?.mass ?? this.mass;
    return this;
  }

  /** Retargets the spring. Its current velocity is kept, so a reversal is smooth. */
  to(target: number, opts?: SpringOptions): this {
    if (opts) this.set(opts);
    this.target = target;
    // Rest thresholds scale with the distance travelled, so pixels and opacity settle equally promptly.
    this.span = Math.max(Math.abs(target - this.value), Math.abs(this.velocity) * 0.05, 0.001);
    if (reducedMotion()) return this.jump(target);
    schedule(this);
    return this;
  }

  jump(v: number): this {
    this.value = this.target = v;
    this.velocity = 0;
    active.delete(this);
    this.onUpdate?.(v);
    this.onRest?.(v);
    return this;
  }

  /** Adds velocity (the ring's rocking, a hop). */
  kick(velocity: number): this {
    this.velocity += velocity;
    this.span = Math.max(this.span, Math.abs(this.velocity) * 0.02);
    if (!reducedMotion()) schedule(this);
    return this;
  }

  get running(): boolean {
    return active.has(this);
  }

  step(dt: number): void {
    // Semi-implicit Euler in sub-steps keeps stiff springs stable at low frame rates.
    const steps = Math.ceil(dt / 0.004);
    const h = dt / steps;
    for (let i = 0; i < steps; i++) {
      const f = -this.stiffness * (this.value - this.target) - this.damping * this.velocity;
      this.velocity += (f / this.mass) * h;
      this.value += this.velocity * h;
    }
    const sp = this.span || 1;
    const done = Math.abs(this.velocity) < sp * 0.05 && Math.abs(this.value - this.target) < sp * 0.004;
    if (done) {
      this.value = this.target;
      this.velocity = 0;
      active.delete(this);
    }
    this.onUpdate?.(this.value);
    if (done) this.onRest?.(this.value);
  }
}

// ---------------------------------------------------------------- springs on an element

export type SpringKey = "x" | "y" | "scale" | "scaleX" | "scaleY" | "rotate" | "opacity";
export type SpringValues = Partial<Record<SpringKey, number>>;

export interface ElementSprings {
  readonly el: HTMLElement | SVGElement;
  readonly state: Record<SpringKey, number>;
  to(target: SpringValues, opts?: SpringOptions): Promise<void>;
  jump(target: SpringValues): ElementSprings;
  kick(velocity: SpringValues): void;
  settled(): boolean;
  stop(): void;
}

const ATTACHED = new WeakMap<Element, ElementSprings>();

/**
 * A group of springs written to one element's transform and opacity in one pass. Calling it again for the
 * same element returns the same group, so a new motion retargets the running one instead of fighting it.
 */
export function springEl(el: HTMLElement | SVGElement, init: SpringValues = {}, opts: SpringOptions = { preset: "smooth" }): ElementSprings {
  const existing = ATTACHED.get(el);
  if (existing) {
    // Re-initialise only keys that are not animating, so an interruption continues from where it is.
    for (const k of Object.keys(init) as SpringKey[]) {
      if (!(existing as ElementSpringsImpl).springs[k]?.running) existing.jump({ [k]: init[k] });
    }
    (existing as ElementSpringsImpl).defaults = opts;
    return existing;
  }
  const g = new ElementSpringsImpl(el, init, opts);
  ATTACHED.set(el, g);
  return g;
}

/** Forgets the springs attached to an element (its inline transform and opacity stay as they are). */
export function detachSprings(el: Element): void {
  const g = ATTACHED.get(el);
  if (g) g.stop();
  ATTACHED.delete(el);
}

class ElementSpringsImpl implements ElementSprings {
  readonly state: Record<SpringKey, number> = { x: 0, y: 0, scale: 1, scaleX: 1, scaleY: 1, rotate: 0, opacity: 1 };
  readonly springs: Partial<Record<SpringKey, Spring>> = {};
  private pending = false;
  private hasTransform: boolean;
  private hasOpacity: boolean;
  defaults: SpringOptions;

  constructor(
    readonly el: HTMLElement | SVGElement,
    init: SpringValues,
    opts: SpringOptions,
  ) {
    Object.assign(this.state, init);
    this.defaults = opts;
    // Only touch `transform` when a transform key is animated, so an opacity-only group never
    // overwrites a transform another group (or CSS) owns.
    this.hasTransform = Object.keys(init).some((k) => k !== "opacity");
    this.hasOpacity = "opacity" in init;
    this.write();
  }

  private write = () => {
    this.pending = false;
    const s = this.state;
    const style = (this.el as HTMLElement).style;
    if (this.hasTransform) {
      style.transform = `translate3d(${s.x}px, ${s.y}px, 0) scale(${s.scale * s.scaleX}, ${s.scale * s.scaleY}) rotate(${s.rotate}deg)`;
    }
    if (this.hasOpacity) style.opacity = String(s.opacity);
  };

  private queue() {
    if (!this.pending) {
      this.pending = true;
      queueMicrotask(this.write);
    }
  }

  to(target: SpringValues, opts?: SpringOptions): Promise<void> {
    const keys = Object.keys(target) as SpringKey[];
    if (keys.some((k) => k !== "opacity")) this.hasTransform = true;
    if (keys.includes("opacity")) this.hasOpacity = true;
    const promises: Promise<void>[] = [];
    for (const k of keys) {
      let s = this.springs[k];
      if (!s) {
        s = new Spring(this.state[k], {
          ...this.defaults,
          onUpdate: (v) => {
            this.state[k] = v;
            this.queue();
          },
        });
        this.springs[k] = s;
      }
      const spring = s;
      promises.push(
        new Promise<void>((resolve) => {
          spring.onRest = () => resolve();
        }),
      );
      spring.to(target[k]!, opts ?? this.defaults);
    }
    return Promise.all(promises).then(() => undefined);
  }

  jump(target: SpringValues): ElementSprings {
    const keys = Object.keys(target) as SpringKey[];
    if (keys.some((k) => k !== "opacity")) this.hasTransform = true;
    if (keys.includes("opacity")) this.hasOpacity = true;
    for (const k of keys) {
      this.state[k] = target[k]!;
      const s = this.springs[k];
      if (s) {
        s.value = s.target = target[k]!;
        s.velocity = 0;
        active.delete(s);
      }
    }
    this.write();
    return this;
  }

  kick(velocity: SpringValues): void {
    for (const k of Object.keys(velocity) as SpringKey[]) this.springs[k]?.kick(velocity[k]!);
  }

  settled(): boolean {
    return Object.values(this.springs).every((s) => !s || !s.running);
  }

  stop(): void {
    for (const s of Object.values(this.springs)) if (s) active.delete(s);
  }
}

// ---------------------------------------------------------------- FLIP

export interface RectLike {
  left: number;
  top: number;
  width: number;
  height: number;
}

/**
 * Animates `el` from the rect it had (`first`) to where it is now, by transform only. Resolves when it
 * has settled (at once under reduced motion). The element's transform is cleared afterwards.
 */
export function flip(el: HTMLElement, first: RectLike | null, opts: SpringOptions = { preset: "smooth" }): Promise<void> {
  if (!first || reducedMotion()) return Promise.resolve();
  const last = el.getBoundingClientRect();
  if (!last.width || !last.height) return Promise.resolve();
  const dx = first.left - last.left;
  const dy = first.top - last.top;
  const sx = first.width / last.width || 1;
  const sy = first.height / last.height || 1;
  if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5 && Math.abs(sx - 1) < 0.002 && Math.abs(sy - 1) < 0.002) return Promise.resolve();
  el.style.transformOrigin = "0 0";
  const s = springEl(el, { x: dx, y: dy, scaleX: sx, scaleY: sy }, opts);
  s.jump({ x: dx, y: dy, scaleX: sx, scaleY: sy });
  return s.to({ x: 0, y: 0, scaleX: 1, scaleY: 1 }, opts).then(() => {
    if (s.settled()) {
      el.style.transform = "";
      el.style.transformOrigin = "";
    }
  });
}

/** A crossfade or rise for parts entering a page: they rise 14 px and fade in, `gap` ms apart. */
export function enterParts(els: Iterable<HTMLElement>, delay = 0, gap = 40, rise = 14): void {
  if (reducedMotion()) return;
  let i = 0;
  for (const el of els) {
    el.style.opacity = "0";
    const s = springEl(el, { y: rise, opacity: 0 }, { preset: "smooth" });
    window.setTimeout(
      () =>
        void s.to({ y: 0, opacity: 1 }).then(() => {
          if (s.settled()) el.style.transform = "";
        }),
      delay + i++ * gap,
    );
  }
}

/** Waits, shortened under reduced motion. For sequencing only; never used to delay a user's action. */
export function wait(ms: number): Promise<void> {
  return new Promise((r) => setTimeout(r, reducedMotion() ? Math.min(ms, 60) : ms));
}
