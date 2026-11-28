/**
 * The screen without debugging, on a device's page (spec/phase3.md 6): the two routes, never by their technical
 * names ("Show it now" is basic view, asked on the device each time; "Full control" is the adb engine, after a
 * one-time setup); waiting for Allow on the device, with Android's own prompt drawn as an illustration; and why a
 * request ended (declined, no answer, busy). The live part itself is the ordinary stage and remote.
 */
import { useState, type CSSProperties, type Ref } from "react";
import { useNow } from "../../lib/useNow";
import type { ScreenSession } from "../../api/contract";
import type { DeskDevice } from "../../tabletop/deskDevice";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/icons";
import { kindNoun } from "../common";

/** Why a basic session ended, in one word (the session's `error` is the device's reason). */
export type BasicEnd = "declined" | "no_answer" | "busy" | "stopped" | "lost" | "viewer";

export function basicEndOf(error: string | null | undefined): BasicEnd {
  const e = (error ?? "").toLowerCase();
  if (!e) return "viewer";
  if (e.startsWith("busy") || e.includes("another device is viewing")) return "busy";
  if (e.includes("no answer")) return "no_answer";
  if (e.includes("connection was lost") || e.includes("lost")) return "lost";
  if (e.includes("stopped") || e.includes("ended")) return "stopped";
  return "declined";
}

/** The routes card: beside the device (320 px) on wide stages, under it (380 px) on narrow ones. */
export function RoutesCard({ d, side, style, innerRef, onBasic, onSetup }: { d: DeskDevice; side: boolean; style: CSSProperties; innerRef?: Ref<HTMLDivElement>; onBasic: () => void; onSetup: () => void }) {
  return (
    <div className={`invite routes ${side ? "controls--side" : "controls--below"}`} role="group" aria-labelledby="rt-h" style={style} ref={innerRef}>
      <h2 className="h-title" id="rt-h">
        See its screen
      </h2>
      <div className="route">
        <Btn kind="primary" size="lg" icon="screen" onClick={onBasic}>
          Show it now
        </Btn>
        <p className="meta">{d.name} asks you to allow it, each time. You can tap and swipe. Protected apps show black.</p>
      </div>
      <div className="route route--full">
        <b>Full control</b>
        <p className="meta">Mouse, keyboard and sound, with nothing to allow each time. Needs a one-time setup on the {kindNoun(d.kind)}.</p>
        <Btn onClick={onSetup}>Set up full control</Btn>
      </div>
    </div>
  );
}

/** The request's own minute (the device gives up after 60 s): seconds left from when it was made. */
function useSecondsLeft(startedAt: number | null): number {
  const [mounted] = useState(() => Date.now());
  const now = useNow(1000);
  return Math.max(0, 60 - Math.floor((now - (startedAt ?? mounted)) / 1000));
}

/** Waiting for Allow on the device: what to do there, the minute running out, Cancel; and the prompt as drawn. */
export function ConsentCards({ d, session, side, onCancel }: { d: DeskDevice; session: ScreenSession | null; side: boolean; onCancel: () => void }) {
  const left = useSecondsLeft(session?.started_at ?? null);
  const allowed = session?.state === "starting" || session?.state === "live";
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <h2>Allow it on {d.name}</h2>
        <p>
          On the {kindNoun(d.kind)}, choose <b>Entire screen</b>, then <b>Start</b>. Nothing is shared until you do.
        </p>
        {/* Said once for screen readers, not every second. */}
        <div className="cwait">
          <span className="spin" aria-hidden="true" />
          <span role="status">Waiting for you</span>
          <span className="tnum" aria-hidden="true">
            0:{String(left).padStart(2, "0")}
          </span>
          <span className="track" aria-hidden="true">
            <i style={{ transform: `scaleX(${left / 60})` }} />
          </span>
        </div>
        <div className="actrow">
          <Btn onClick={onCancel}>Cancel</Btn>
        </div>
      </div>
      <figure className="illus" style={{ margin: 0 }}>
        <figcaption>
          <Icon name={d.kind === "tablet" ? "screen" : "phone"} size={16} />
          On {d.name}
        </figcaption>
        <div className="mock" aria-hidden="true" style={{ padding: 6 }}>
          <div className="dlg-mock cap-mock">
            <b>Start recording or casting with AxiHub?</b>
            <span className="cap-pick">
              Entire screen<span aria-hidden="true">▾</span>
            </span>
            <div className="dbtns">
              <span>Cancel</span>
              <span className={`cap-start${allowed ? " on" : ""}`}>Start</span>
            </div>
          </div>
        </div>
      </figure>
    </div>
  );
}

/** Declined, no answer, busy (spec 6.5): what happened, and Ask again. */
export function BasicEndedCard({ d, end, side, onAgain, onSetup }: { d: DeskDevice; end: "declined" | "no_answer" | "busy"; side: boolean; onAgain: () => void; onSetup: () => void }) {
  const noun = kindNoun(d.kind);
  const t = {
    declined: [`${d.name} said no`, `Someone chose Cancel on the ${noun}, so nothing was shared.`],
    no_answer: [`No one answered on ${d.name}`, `The request waited a minute. Have the ${noun} at hand, then ask again.`],
    busy: [`Another device is already looking at it`, `One device at a time can see ${d.name}’s screen. Stop it there, then ask again.`],
  }[end];
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card" role="alert">
        <h2>{t[0]}</h2>
        <p>{t[1]}</p>
        <div className="actrow">
          <Btn kind="primary" icon="refresh" onClick={onAgain}>
            Ask again
          </Btn>
          <Btn kind="quiet" onClick={onSetup}>
            Set up full control
          </Btn>
        </div>
      </div>
    </div>
  );
}

/** "Show me how" for view only: where the device's own AxiHub lets this PC tap and type. */
export function ShowMeHowDialog({ d, open, onClose }: { d: DeskDevice; open: boolean; onClose: () => void }) {
  return (
    <Dialog
      open={open}
      title={`Let this PC tap on ${d.name}`}
      onEscape={onClose}
      actions={
        <Btn kind="primary" data-autofocus onClick={onClose}>
          Got it
        </Btn>
      }
    >
      <p>
        On {d.name}, open <b>AxiHub › Settings › Tap and type from your devices</b> and follow the steps. Android asks you to turn on AxiHub under <b>Accessibility</b>. You do this once.
      </p>
    </Dialog>
  );
}
