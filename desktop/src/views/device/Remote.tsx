/**
 * The remote (DESIGN.md 5.5): beside the device in a 292 px paper card on stages at least 720 px wide,
 * under it as a row of icon buttons on narrower ones. Your pointer (Touch | Mouse), the device's buttons,
 * what applies while it is open, and Own window / Stop.
 *
 * In basic view (spec/phase3.md 6.4) there is no pointer choice: a line says it works like a finger (or, view
 * only, that tapping needs control turned on there), the limits are said plainly, and full control is offered.
 * In a paper's rail only the phone's keys and Own window / Stop remain.
 */
import { useRef } from "react";
import { reducedMotion, springEl } from "../../motion/spring";
import type { DeviceAction } from "../../screen-player";
import type { LiveView } from "../../live/liveStore";
import { Segmented } from "../../ui/controls";
import { Icon, type IconName } from "../../ui/icons";

export interface RemoteProps {
  name: string;
  noun: string;
  view: LiveView;
  side: boolean;
  canPop: boolean;
  onMode: (m: "touch" | "mouse") => void;
  onKey: (a: DeviceAction) => void;
  onSound: (on: boolean) => void;
  onDark: (on: boolean) => void;
  onPop: () => void;
  onStop: () => void;
  style?: React.CSSProperties;
  innerRef?: React.Ref<HTMLDivElement>;
  /** Basic view: touch only. */
  basic?: boolean;
  /** Basic view without control on the device: the keys are disabled. */
  viewOnly?: boolean;
  /** Under the device in a paper's rail. */
  rail?: boolean;
  onFull?: () => void;
  onHowControl?: () => void;
}

function Key({ icon, label, title, action, disabled, onKey, size = 18 }: { icon: IconName; label: string; title?: string; action: DeviceAction; disabled: boolean; onKey: (a: DeviceAction) => void; size?: number }) {
  const ref = useRef<HTMLButtonElement>(null);
  return (
    <button
      ref={ref}
      className="ibtn"
      type="button"
      aria-label={label}
      title={title ?? label}
      disabled={disabled}
      onClick={() => {
        onKey(action);
        // Each press scales the key to 88% and springs back (bouncy).
        if (ref.current && !reducedMotion()) {
          const s = springEl(ref.current, { scale: 0.88 }, { preset: "bouncy" });
          s.jump({ scale: 0.88 });
          void s.to({ scale: 1 });
        }
      }}
    >
      <Icon name={icon} size={size} />
    </button>
  );
}

export function Remote({ name, noun, view, side, canPop, onMode, onKey, onSound, onDark, onPop, onStop, style, innerRef, basic, viewOnly, rail, onFull, onHowControl }: RemoteProps) {
  const off = view.phase !== "on" || !!viewOnly;
  const cls = `controls ${side ? "controls--side" : "controls--below"}${basic ? " controls--basic" : ""}${rail ? " controls--rail" : ""}`;
  if (basic)
    return (
      <div className={cls} role="group" aria-label={`Controls for ${name}’s screen`} style={style} ref={innerRef}>
        <div className="grp">
          <span className="gl">Your pointer</span>
          {viewOnly ? (
            <>
              <p className="basic-line">
                <Icon name="eyeoff" size={18} />
                <span>
                  <b>View only.</b> To tap and type from here, turn on control in AxiHub on the {noun}. Once is enough.
                </span>
              </p>
              <button className="btn btn--sm" type="button" onClick={onHowControl}>
                Show me how
              </button>
            </>
          ) : (
            <p className="basic-line">
              <Icon name="touch" size={18} />
              <span>
                <b>Like a finger.</b> Dragging scrolls. Typing goes into the field you tapped.
              </span>
            </p>
          )}
        </div>
        <div className="grp">
          <span className="gl">The {noun}’s buttons</span>
          <div className="row">
            <span className="navkeys" role="group" aria-label={`${name}’s buttons`}>
              <Key icon="navback" label="Back" title="Back (or right-click the screen)" action="back" disabled={off} onKey={onKey} />
              <Key icon="navhome" label="Home" action="home" disabled={off} onKey={onKey} />
              <Key icon="navrec" label="Recent apps" action="app_switch" disabled={off} onKey={onKey} />
            </span>
            <span className="vsep" aria-hidden="true" />
            <span className="navkeys" role="group" aria-label="Volume">
              <Key icon="voldown" label="Volume down" action="volume_down" disabled={off} onKey={onKey} size={19} />
              <Key icon="volup" label="Volume up" action="volume_up" disabled={off} onKey={onKey} size={19} />
            </span>
          </div>
        </div>
        <div className="grp">
          <span className="gl">Basic view</span>
          <p className="limits">Protected apps, such as banking and video, show black here. Mouse, keyboard shortcuts and keeping the {noun} dark need full control.</p>
          <button className="lnk" type="button" onClick={onFull}>
            Set up full control
          </button>
        </div>
        <div className="row endrow">
          <button className="btn popbtn" type="button" title="Open in its own window" aria-label="Own window" disabled={!canPop || view.phase === "starting"} onClick={onPop}>
            <Icon name="popout" size={18} />
            <span className="lb">Own window</span>
          </button>
          <button className="btn popbtn" type="button" title="Stop showing the screen" aria-label="Stop" onClick={onStop}>
            <Icon name="x" size={18} />
            <span className="lb">Stop</span>
          </button>
        </div>
      </div>
    );
  return (
    <div className={cls} role="group" aria-label={`Controls for ${name}’s screen`} style={style} ref={innerRef}>
      <div className="grp">
        <span className="gl">Your pointer</span>
        <Segmented
          label={`How your pointer works on ${name}`}
          value={view.mode}
          onChange={onMode}
          options={[
            { value: "touch", label: "Touch", icon: "touch" },
            { value: "mouse", label: "Mouse", icon: "mouse" },
          ]}
        />
        <p className="cap">{view.mode === "touch" ? "Like a finger: dragging scrolls" : "Like a mouse: dragging selects text"}</p>
      </div>
      <div className="grp">
        <span className="gl">The {noun}’s buttons</span>
        <div className="row">
          <span className="navkeys" role="group" aria-label={`${name}’s buttons`}>
            <Key icon="navback" label="Back" title="Back (or right-click the screen)" action="back" disabled={off} onKey={onKey} />
            <Key icon="navhome" label="Home" action="home" disabled={off} onKey={onKey} />
            <Key icon="navrec" label="Recent apps" action="app_switch" disabled={off} onKey={onKey} />
          </span>
          <span className="vsep" aria-hidden="true" />
          <span className="navkeys" role="group" aria-label="Volume">
            <Key icon="voldown" label="Volume down" action="volume_down" disabled={off} onKey={onKey} size={19} />
            <Key icon="volup" label="Volume up" action="volume_up" disabled={off} onKey={onKey} size={19} />
          </span>
        </div>
      </div>
      <div className="grp">
        <span className="gl">While it’s open</span>
        <button className="tg" type="button" role="switch" aria-checked={view.sound} title={`Play ${name}’s sound on this PC`} onClick={() => onSound(!view.sound)}>
          <Icon name="vol" size={19} />
          <span className="lb">Sound on this PC</span>
          <span className="sw" aria-hidden="true" aria-checked={view.sound} />
        </button>
        <button className="tg" type="button" role="switch" aria-checked={view.dark} title={`Keep the ${noun}’s own screen dark`} onClick={() => onDark(!view.dark)}>
          <Icon name="eyeoff" size={19} />
          <span className="lb">Keep the {noun}’s screen dark</span>
          <span className="sw" aria-hidden="true" aria-checked={view.dark} />
        </button>
      </div>
      <div className="row endrow">
        <button className="btn popbtn" type="button" title="Open in its own window" aria-label="Own window" disabled={!canPop || view.phase === "starting"} onClick={onPop}>
          <Icon name="popout" size={18} />
          <span className="lb">Own window</span>
        </button>
        <button className="btn popbtn" type="button" title="Stop showing the screen" aria-label="Stop" onClick={onStop}>
          <Icon name="x" size={18} />
          <span className="lb">Stop</span>
        </button>
      </div>
    </div>
  );
}
