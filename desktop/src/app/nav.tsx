/**
 * Navigation and the transitions between views (DESIGN.md 9.2):
 *
 * - Pick up a device: the object flies from its place on the desk to the stage (FLIP, translate and scale
 *   only, the gentle spring); everything else on the desk slides down 60 px and fades, nearest last; the head
 *   and the column's parts rise 14 px and fade in, 40 ms apart from 140 ms. The live screen starts when the
 *   flight settles (`flightOf`).
 * - Put it down: the page fades out in 140 ms; the object flies from the stage to its place; the other
 *   objects rise 40 px into place, 28 ms apart.
 * - Anything else: a crossfade with a 10 px rise.
 * - Interruption: going back during a flight flies the object back from wherever it is.
 * - Reduced motion: no travel, a 150 ms crossfade.
 *
 * The page that leaves is a static copy of its DOM, so React only ever renders the current view.
 */
import { createContext, useCallback, useContext, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { enterParts, flip, reducedMotion, springEl } from "../motion/spring";
import { backOf, routeKey, type Route } from "./route";

interface Pending {
  kind: "fade" | "none" | "pickup" | "putdown";
  id?: string;
  from?: DOMRect | null;
  clone?: HTMLElement | null;
}

interface NavCtx {
  route: Route;
  go: (r: Route, opts?: { transition?: Pending["kind"] }) => void;
  back: () => void;
}

const Ctx = createContext<NavCtx | null>(null);

export function useNav(): NavCtx {
  const c = useContext(Ctx);
  if (!c) throw new Error("useNav must be used inside <NavProvider>");
  return c;
}

// ---------------------------------------------------------------- flights

const flights = new Map<string, { promise: Promise<void>; resolve: () => void }>();

/** Resolves when the device's pick-up flight has settled (at once when there is none). */
export function flightOf(id: string): Promise<void> {
  return flights.get(id)?.promise ?? Promise.resolve();
}

function startFlight(id: string) {
  let resolve = () => {};
  const promise = new Promise<void>((r) => (resolve = r));
  flights.set(id, { promise, resolve });
  return () => {
    resolve();
    if (flights.get(id)?.promise === promise) flights.delete(id);
  };
}

// ---------------------------------------------------------------- provider and page host

const HostCtx = createContext<{ register: (host: HTMLDivElement | null, leave: HTMLDivElement | null) => void } | null>(null);

export function NavProvider({ initial, children }: { initial: Route; children: ReactNode }) {
  const [route, setRoute] = useState<Route>(initial);
  const routeRef = useRef(route);
  useLayoutEffect(() => {
    routeRef.current = route;
  }, [route]);
  const hostRef = useRef<HTMLDivElement>(null);
  const leaveRef = useRef<HTMLDivElement>(null);
  const pending = useRef<Pending | null>(null);

  const go = useCallback((next: Route, opts: { transition?: Pending["kind"] } = {}) => {
    const cur = routeRef.current;
    if (routeKey(cur) === routeKey(next)) {
      routeRef.current = next;
      setRoute(next);
      return;
    }
    const page = hostRef.current?.firstElementChild as HTMLElement | null;
    let kind: Pending["kind"] = opts.transition ?? "fade";
    let id: string | undefined;
    let from: DOMRect | null = null;
    if (!opts.transition && page) {
      if (cur.view === "home" && next.view === "device") {
        const obj = page.querySelector<HTMLElement>(`[data-slot="${cssId(next.id)}"] .dv`);
        if (obj) {
          kind = "pickup";
          id = next.id;
          from = obj.getBoundingClientRect();
        }
      } else if (cur.view === "device" && next.view === "home") {
        const obj = page.querySelector<HTMLElement>(".stage-obj .dv");
        if (obj) {
          kind = "putdown";
          id = cur.id;
          from = obj.getBoundingClientRect();
        }
      }
    }
    // A page still leaving from an earlier navigation goes now (interruption).
    if (leaveRef.current) leaveRef.current.replaceChildren();
    let clone: HTMLElement | null = null;
    if (page && kind !== "none" && leaveRef.current) {
      clone = page.cloneNode(true) as HTMLElement;
      clone.classList.add("leaving");
      clone.setAttribute("aria-hidden", "true");
      clone.setAttribute("inert", "");
      clone.querySelectorAll("[id]").forEach((e) => e.removeAttribute("id"));
      leaveRef.current.appendChild(clone);
    }
    pending.current = { kind, id, from, clone };
    routeRef.current = next;
    setRoute(next);
  }, []);

  const back = useCallback(() => go(backOf(routeRef.current)), [go]);

  useLayoutEffect(() => {
    const p = pending.current;
    pending.current = null;
    const page = hostRef.current?.firstElementChild as HTMLElement | null;
    if (!p || !page) return;
    // Views that lay themselves out from their measured size (the desk, the stage) re-render once, before
    // paint, after their first layout effect: start the motion after that, still before the first frame.
    queueMicrotask(() => {
      runTransition(p, page);
      // Focus moves to the new view's heading (put-down returns it to the device instead).
      if (p.kind !== "putdown") {
        const h1 = page.querySelector<HTMLElement>("h1");
        if (h1) {
          h1.setAttribute("tabindex", "-1");
          h1.focus({ preventScroll: true });
        }
      }
    });
  }, [route]);

  const value = useMemo(() => ({ route, go, back }), [route, go, back]);
  const hosts = useMemo(
    () => ({
      register: (host: HTMLDivElement | null, leave: HTMLDivElement | null) => {
        hostRef.current = host;
        leaveRef.current = leave;
      },
    }),
    [],
  );
  return (
    <Ctx.Provider value={value}>
      <HostCtx.Provider value={hosts}>{children}</HostCtx.Provider>
    </Ctx.Provider>
  );
}

/** Where the views are drawn: the current one, and a static copy of the one leaving. */
export function PageHost({ children }: { children: ReactNode }) {
  const h = useContext(HostCtx);
  if (!h) throw new Error("PageHost must be inside <NavProvider>");
  const host = useRef<HTMLDivElement>(null);
  const leave = useRef<HTMLDivElement>(null);
  const { register } = h;
  // Registered before the provider's own layout effect runs the transition (children's effects run first).
  useLayoutEffect(() => register(host.current, leave.current), [register]);
  return (
    <main className="view" id="view">
      <div className="leavehost" ref={leave} />
      <div className="pagehost" ref={host}>
        {children}
      </div>
    </main>
  );
}

function cssId(id: string): string {
  return id.replace(/["\\]/g, "\\$&");
}

function removeLater(el: HTMLElement | null | undefined, ms: number) {
  if (!el) return;
  window.setTimeout(() => el.remove(), ms);
}

function runTransition(p: Pending, page: HTMLElement) {
  const reduced = reducedMotion();
  const clone = p.clone ?? null;
  if (p.kind === "none") {
    clone?.remove();
    return;
  }
  if (reduced) {
    // No travel: a short fade so the change is still perceptible.
    page.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 150, easing: "ease" });
    if (clone) {
      clone.style.zIndex = "1";
      clone.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 150, easing: "ease", fill: "forwards" });
      removeLater(clone, 160);
    }
    if (p.id) flights.get(p.id)?.resolve();
    return;
  }

  if (p.kind === "pickup" && p.id) {
    const done = startFlight(p.id);
    const id = cssId(p.id);
    if (clone) {
      clone.style.zIndex = "0";
      const picked = clone.querySelector<HTMLElement>(`[data-slot="${id}"] .dv`);
      if (picked) picked.style.visibility = "hidden";
      const fx = p.from ? p.from.left + p.from.width / 2 : window.innerWidth / 2;
      const parts = [...clone.querySelectorAll<HTMLElement>(".slot, .footprint, .shelfrow, .home-head, .dstack, .scene-shelf")].filter((s) => !picked || !s.contains(picked));
      for (const s of parts) {
        const r = s.getBoundingClientRect();
        const dist = Math.abs(r.left + r.width / 2 - fx);
        window.setTimeout(() => void springEl(s, { y: 0, opacity: 1 }, { preset: "smooth" }).to({ y: 60, opacity: 0 }), Math.min(120, dist * 0.12));
      }
      clone.querySelectorAll<HTMLElement>(".scene-desk").forEach((d) => void springEl(d, { opacity: 1 }, { preset: "smooth" }).to({ opacity: 0 }));
      removeLater(clone, 560);
    }
    page.style.zIndex = "1";
    const obj = page.querySelector<HTMLElement>(".stage-obj .dv");
    if (obj && p.from) {
      // Above the remote and the cards while it flies.
      const holder = obj.closest<HTMLElement>(".stage-obj");
      if (holder) holder.style.zIndex = "6";
      void flip(obj, p.from, { preset: "gentle" }).then(() => {
        if (holder) holder.style.zIndex = "";
        done();
      });
    } else done();
    enterParts(page.querySelectorAll<HTMLElement>(".stage-head > *, .sheet > *, .controls, .invite, .help > *"), 140);
    page.querySelectorAll<HTMLElement>(".stage-scene .scene-desk").forEach((d) => {
      d.style.opacity = "0";
      void springEl(d, { opacity: 0 }, { preset: "smooth" })
        .to({ opacity: 1 })
        .then(() => (d.style.opacity = ""));
    });
    return;
  }

  if (p.kind === "putdown" && p.id) {
    const id = cssId(p.id);
    if (clone) {
      clone.style.zIndex = "2";
      const obj = clone.querySelector<HTMLElement>(".stage-obj .dv");
      if (obj) obj.style.visibility = "hidden";
      clone.style.transition = "opacity 140ms ease";
      requestAnimationFrame(() => (clone.style.opacity = "0"));
      removeLater(clone, 180);
    }
    const target = page.querySelector<HTMLElement>(`[data-slot="${id}"] .dv`);
    const scene = page.querySelector<HTMLElement>(".scene");
    if (target && p.from) {
      if (scene) scene.style.overflow = "visible";
      const slot = target.closest<HTMLElement>(".slot, .shelfrow");
      if (slot) slot.style.zIndex = "5";
      void flip(target, p.from, { preset: "gentle" }).then(() => {
        if (slot) slot.style.zIndex = "";
        if (scene) scene.style.overflow = "";
      });
    }
    const others = [...page.querySelectorAll<HTMLElement>(".slot, .footprint, .shelfrow, .dstack")].filter((s) => !target || !s.contains(target));
    others.forEach((s, i) => {
      s.style.opacity = "0";
      const sp = springEl(s, { y: 40, opacity: 0 }, { preset: "smooth" });
      window.setTimeout(
        () =>
          void sp.to({ y: 0, opacity: 1 }).then(() => {
            if (sp.settled()) s.style.transform = "";
          }),
        60 + i * 28,
      );
    });
    enterParts(page.querySelectorAll<HTMLElement>(".home-head"), 80);
    const btn = page.querySelector<HTMLElement>(`[data-slot="${id}"] [data-open]`);
    btn?.focus({ preventScroll: true });
    return;
  }

  // A crossfade with a small rise.
  if (clone) {
    clone.style.zIndex = "0";
    void springEl(clone, { opacity: 1 }, { preset: "snappy" })
      .to({ opacity: 0 })
      .then(() => clone.remove());
  }
  page.style.zIndex = "1";
  page.style.opacity = "0";
  const s = springEl(page, { opacity: 0, y: 10 }, { preset: "smooth" });
  void s.to({ opacity: 1, y: 0 }).then(() => {
    if (s.settled()) {
      page.style.transform = "";
      page.style.opacity = "";
    }
  });
}
