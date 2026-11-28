/**
 * A pop-out window (DESIGN.md 5.7): a device's live screen on its own. AxiHub's own title bar (the mark, the
 * device's name, "AxiHub", Keep on top, Back into AxiHub, Close), the live screen at the device's aspect
 * with the same control model as in the page, and a footer with Touch | Mouse and Back, Home, Recent apps.
 *
 * In the app this fills a separate window (`native`); in a browser preview it floats over the page.
 */
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent as RPointerEvent, type ReactNode } from "react";
import type { LiveStore, LiveView } from "../../live/liveStore";
import type { DeviceAction } from "../../screen-player";
import { Icon, Mark } from "../../ui/icons";

export interface PopoutProps {
  id: string;
  name: string;
  live: LiveStore;
  view: LiveView;
  native: boolean;
  pinned: boolean;
  onPin: (on: boolean) => void;
  onDock: () => void;
  onClose: () => void;
  /** In-page only: the title bar drags the window. */
  onDragStart?: (e: RPointerEvent) => void;
  style?: CSSProperties;
  onPointerDown?: () => void;
  winRef?: React.Ref<HTMLElement>;
  screenStyle?: CSSProperties;
}

export function PopoutWindow({ id, name, live, view, native, pinned, onPin, onDock, onClose, onDragStart, style, onPointerDown, winRef, screenStyle }: PopoutProps) {
  const screenRef = useRef<HTMLDivElement>(null);
  const [focus, setFocus] = useState(false);
  const [hover, setHover] = useState(false);
  const playing = view.phase === "on";

  // The session's canvas lives in this window's screen.
  useLayoutEffect(() => {
    const host = screenRef.current;
    const canvas = live.canvasOf(id);
    if (host && canvas && canvas.parentElement !== host) host.prepend(canvas);
  });

  useEffect(() => {
    const canvas = live.canvasOf(id);
    if (!canvas) return;
    canvas.setAttribute("role", "application");
    canvas.setAttribute("aria-label", `${name}’s screen. Click to control it; your keyboard then goes to it. Press Escape twice to stop.`);
    let lastEsc = 0;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const t = Date.now();
      if (t - lastEsc < 600) {
        e.preventDefault();
        e.stopImmediatePropagation();
        canvas.blur();
        lastEsc = 0;
        return;
      }
      lastEsc = t;
      if (live.view(id).mode === "touch") {
        e.preventDefault();
        e.stopImmediatePropagation();
        live.action(id, "back");
      }
    };
    const onFocus = () => setFocus(true);
    const onBlur = () => setFocus(false);
    canvas.addEventListener("keydown", onKey, true);
    canvas.addEventListener("focus", onFocus);
    canvas.addEventListener("blur", onBlur);
    return () => {
      canvas.removeEventListener("keydown", onKey, true);
      canvas.removeEventListener("focus", onFocus);
      canvas.removeEventListener("blur", onBlur);
    };
  }, [live, id, name, view.phase]);

  const key = (a: DeviceAction) => live.action(id, a);
  const hint: ReactNode = !playing ? null : focus ? (view.pointerLocked ? <>Esc gives the pointer back</> : <>Your keyboard goes to {name} · Esc Esc to stop</>) : hover ? <>Click to control {name}</> : null;

  return (
    <section
      className={`popwin${native ? " popwin--native" : ""}${pinned ? " pinned" : ""}`}
      role={native ? undefined : "dialog"}
      aria-label={`${name}, its screen in its own window`}
      style={style}
      ref={winRef as React.Ref<HTMLElement>}
      onPointerDown={onPointerDown}
    >
      <header className="pw-bar" data-tauri-drag-region={native ? "" : undefined} onPointerDown={native ? undefined : onDragStart}>
        <span data-tauri-drag-region={native ? "" : undefined} style={{ display: "contents" }}>
          <Mark size={16} />
        </span>
        <b data-tauri-drag-region={native ? "" : undefined}>{name}</b>
        <span className="pw-sub" data-tauri-drag-region={native ? "" : undefined}>
          AxiHub
        </span>
        <button className="pw-ib" type="button" aria-pressed={pinned} title="Keep on top" aria-label="Keep on top" onClick={() => onPin(!pinned)}>
          <Icon name="pin" size={15} />
        </button>
        <button className="pw-ib" type="button" title="Back into AxiHub" aria-label="Show it back in AxiHub" onClick={onDock}>
          <Icon name="screen" size={15} />
        </button>
        <button className="pw-ib close" type="button" title="Close the window" aria-label="Close the window (stops showing the screen)" onClick={onClose}>
          <Icon name="x" size={15} />
        </button>
      </header>
      <div
        className={`pw-screen${focus && playing ? " is-focus" : ""}${view.phase === "lost" || view.phase === "failed" ? " frozen" : ""}`}
        ref={screenRef}
        style={screenStyle}
        onPointerEnter={() => setHover(true)}
        onPointerLeave={() => setHover(false)}
      >
        <div className={`pw-hint${hint ? " on" : ""}`} role="status">
          {hint}
        </div>
        {view.phase === "starting" ? (
          <div className="lost" style={{ background: "#0c0d0f" }}>
            <span className="spin" aria-hidden="true" />
            <span>Starting the screen</span>
          </div>
        ) : null}
        {view.phase === "lost" ? (
          <div className="lost" role="alert">
            <b>The screen stopped</b>
            <span>{view.retryIn !== null ? `Trying again in ${view.retryIn} s.` : (view.message ?? "")}</span>
            <button className="btn btn--sm" type="button" onClick={() => live.retry(id)}>
              <Icon name="refresh" size={16} />
              Try now
            </button>
          </div>
        ) : null}
        {view.phase === "failed" ? (
          <div className="lost" role="alert">
            <b>Couldn’t get the screen back</b>
            <span>{view.message ?? ""}</span>
            <button className="btn btn--sm" type="button" onClick={() => live.retry(id)}>
              <Icon name="refresh" size={16} />
              Try again
            </button>
          </div>
        ) : null}
        {playing && view.asleep ? (
          <div className="lost" style={{ background: "rgba(5,5,6,.6)" }}>
            <b>Its screen is off</b>
            <button className="btn btn--sm" type="button" onClick={() => key("power")}>
              <Icon name="power" size={16} />
              Wake it
            </button>
          </div>
        ) : null}
      </div>
      <footer className="pw-keys">
        {/* Basic view is touch only: no pointer choice (spec/phase3.md 6.4). */}
        <span className="pw-seg" role="radiogroup" aria-label="Your pointer" hidden={view.route === "basic"}>
          {(["touch", "mouse"] as const).map((m) => (
            <button
              key={m}
              type="button"
              role="radio"
              aria-checked={view.mode === m}
              tabIndex={view.mode === m ? 0 : -1}
              onClick={() => live.setMode(id, m)}
              onKeyDown={(e) => {
                if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
                  e.preventDefault();
                  live.setMode(id, view.mode === "touch" ? "mouse" : "touch");
                }
              }}
            >
              <Icon name={m} size={15} />
              {m === "touch" ? "Touch" : "Mouse"}
            </button>
          ))}
        </span>
        <span className="pw-nav">
          <button className="pw-ib" type="button" aria-label="Back" title="Back" disabled={!playing} onClick={() => key("back")}>
            <Icon name="navback" size={14} />
          </button>
          <button className="pw-ib" type="button" aria-label="Home" title="Home" disabled={!playing} onClick={() => key("home")}>
            <Icon name="navhome" size={14} />
          </button>
          <button className="pw-ib" type="button" aria-label="Recent apps" title="Recent apps" disabled={!playing} onClick={() => key("app_switch")}>
            <Icon name="navrec" size={14} />
          </button>
        </span>
      </footer>
    </section>
  );
}
