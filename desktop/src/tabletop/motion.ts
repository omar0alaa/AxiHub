/** Motion that belongs to device objects: the hover lift, the hop, and the ring's rocking. */
import { useCallback, useEffect, useRef, type RefObject } from "react";
import { reducedMotion, springEl } from "../motion/spring";

/** Sets the pivot an element rocks around (kept out of the effect body for the hooks linter). */
function pivot(el: HTMLElement, origin: string) {
  el.style.transformOrigin = origin;
}

/**
 * Lifting an object by y px moves only its body and scales the contact shadow by 1 + 0.012y and fades it by
 * 1 - 0.03y, so it looks raised, not moved (DESIGN.md 3.5).
 */
export function useLift() {
  const body = useRef<HTMLDivElement>(null);
  const shadow = useRef<HTMLElement>(null);
  const lift = useCallback((y: number) => {
    if (body.current) void springEl(body.current, {}, { preset: "smooth" }).to({ y: -y }, { preset: "smooth" });
    if (shadow.current) void springEl(shadow.current, {}, { preset: "smooth" }).to({ scale: 1 + y * 0.012, opacity: Math.max(0.3, 1 - y * 0.03) }, { preset: "smooth" });
  }, []);
  return { body, shadow, lift };
}

/** A small hop (lifted 10 px, bouncy) when `count` changes: a file arrived. */
export function useHop(body: RefObject<HTMLDivElement | null>, count: number) {
  const first = useRef(count);
  useEffect(() => {
    if (count === first.current || !body.current || reducedMotion()) return;
    const s = springEl(body.current, {}, { preset: "bouncy" });
    s.jump({ y: -10 });
    void s.to({ y: 0 }, { preset: "bouncy" });
  }, [count, body]);
}

/**
 * Ringing: the object rocks around a point at 85% of its height, a velocity kick of 120 deg/s every 900 ms
 * into a stiff, lightly damped spring (900/9). Stopping settles it from wherever it is. Still under reduced
 * motion (the face and the toast still say Ringing).
 */
export function useRing(body: RefObject<HTMLDivElement | null>, ringing: boolean) {
  useEffect(() => {
    const el = body.current;
    if (!el || !ringing || reducedMotion()) return;
    pivot(el, "50% 85%");
    const s = springEl(el, {}, { preset: "smooth" });
    void s.to({ rotate: 0 }, { stiffness: 900, damping: 9, mass: 1 });
    const kick = () => s.kick({ rotate: 120 });
    kick();
    const t = window.setInterval(kick, 900);
    return () => {
      window.clearInterval(t);
      void s.to({ rotate: 0 }, { stiffness: 900, damping: 9, mass: 1 }).then(() => {
        if (s.settled()) pivot(el, "");
      });
    };
  }, [body, ringing]);
}
