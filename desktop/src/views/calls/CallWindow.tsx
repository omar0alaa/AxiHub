/**
 * The call window (spec/phase3.md 3.1, 3.2): a call ringing on the phone, the call in progress, a call being placed,
 * and the moment it ends. In the app it is a small window of its own (callwin.html), always on top and never
 * taking the keyboard; with the mock backend the same card lies over the page at the bottom right.
 *
 * - Ringing: the phone drawn 64 px tall with its face in the `call` state, rocking like the desk's ringing (the
 *   one continuous motion here, and a true one); Decline, Silence (then "Silenced", and the rocking stops), Answer
 *   ("Answer on phone" when this PC does not carry the sound, with a line saying where the sound stays).
 * - In a call: who, the duration ticking (" · Muted"), Open in AxiHub; Hear it on This PC | The phone when the
 *   phone line carries the call (a line confirms the move: a toast would need the main window); Mute, Hang up.
 * - Placing a call: "Calling", Mute disabled, Cancel. Ended: "Call ended · 3:07", "Declined" or "Cancelled" for
 *   1.6 s, then it fades 8 px down and goes (`onHidden`).
 * - Arrival: rises 24 px from .98 with the bouncy spring, announced assertively. Reduced motion: no travel, no rocking.
 */
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { CallAction, CallInfo, SimInfo } from "../../api/contract";
import { errorMessage } from "../../api/contract";
import type { LineCall } from "../../api/shell";
import { callDuration, callerName, heardOn, simWords, type CallSound } from "../../lib/calls";
import { useNow } from "../../lib/useNow";
import { flip, reducedMotion, springEl } from "../../motion/spring";
import { NO_FACE_DATA, type DeskDevice } from "../../tabletop/deskDevice";
import { Device } from "../../tabletop/Device";
import { Face } from "../../tabletop/Face";
import { measure } from "../../tabletop/models";
import { useRing } from "../../tabletop/motion";
import { Icon } from "../../ui/icons";
import "../../styles/callwin.css";

export interface CallWindowProps {
  /** The call to show (a ringing one first); null when none is left. */
  call: CallInfo | null;
  /** The phone the call is on, for its name and its drawing. */
  phone: DeskDevice | null;
  sims: readonly SimInfo[];
  sound: CallSound;
  /** The phone-line call that is this call, when the phone line carries it (where its sound is). */
  lineCall: LineCall | null;
  /** "Hear it on" can be offered. */
  canRoute: boolean;
  /** Silenced on this PC. */
  silenced: boolean;
  /** Its own window (fills it) rather than a card over the page. */
  window?: boolean;
  onAction: (call: CallInfo, action: CallAction) => Promise<void>;
  onRoute: (call: CallInfo, to: "pc" | "phone") => Promise<void>;
  onOpen: (call: CallInfo) => void;
  /** "Talk through this PC": the setup, on the phone's Calls paper. */
  onSetup: (call: CallInfo) => void;
  /** It has said the call ended and faded out. */
  onHidden: () => void;
  /** Its height changed (its own window follows). */
  onHeight?: (height: number) => void;
}

const GENERIC_PHONE: DeskDevice = {
  id: "phone",
  self: false,
  name: "the phone",
  kind: "phone",
  model: null,
  modelName: null,
  system: null,
  state: "online",
  battery: null,
  network: null,
  path: null,
  rtt: null,
  lastSeen: null,
  paired: null,
};

/** The phone drawn small, its face saying "Incoming call" or the duration, rocking while it rings. */
function DrawnPhone({ phone, ctx, rocking }: { phone: DeskDevice; ctx: { mode: "call" | "incall"; who: string; dur?: string }; rocking: boolean }) {
  const body = useRef<HTMLDivElement>(null);
  useRing(body, rocking);
  const k = 64 / measure(phone, 1).h;
  const g = measure(phone, k);
  return (
    <span className="cw-obj" aria-hidden="true">
      <Device device={phone} k={k} bodyRef={body} face={<Face d={phone} data={NO_FACE_DATA} ctx={ctx} glass={{ w: g.screen.w, h: g.screen.h }} />} />
    </span>
  );
}

type Ended = { call: CallInfo; text: string; phone: DeskDevice | null };

export function CallWindow(p: CallWindowProps) {
  const { call, phone, sims, sound, lineCall, canRoute, silenced } = p;
  const root = useRef<HTMLElement>(null);
  const [ended, setEnded] = useState<Ended | null>(null);
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  const [busy, setBusy] = useState<CallAction | "route" | null>(null);
  const declined = useRef<string | null>(null);
  const last = useRef<CallInfo | null>(null);
  const lastPhone = useRef<DeskDevice | null>(phone);
  const now = useNow(1000);
  const shown = call ?? ended?.call ?? null;
  useEffect(() => {
    if (phone) lastPhone.current = phone;
  }, [phone]);

  // A call that goes away: say how it ended for 1.6 s, then fade out 8 px down and go.
  useEffect(() => {
    const prev = last.current;
    last.current = call;
    if (call) {
      queueMicrotask(() => setEnded(null));
      return;
    }
    if (!prev) return;
    const text = declined.current === prev.id ? "Declined" : prev.state === "dialing" ? "Cancelled" : prev.connected_at ? `Call ended · ${callDuration(prev, Date.now())}` : "Call ended";
    const phoneThen = lastPhone.current;
    queueMicrotask(() => {
      setEnded({ call: prev, text, phone: phoneThen });
      setNote(null);
    });
    const t = window.setTimeout(() => {
      const el = root.current;
      const done = () => {
        setEnded(null);
        p.onHidden();
      };
      if (!el || reducedMotion()) return done();
      void springEl(el, { opacity: 1, y: 0 }, { preset: "snappy" })
        .to({ opacity: 0, y: 8 })
        .then(done);
    }, 1600);
    return () => window.clearTimeout(t);
    // onHidden is the caller's; a new one each render must not restart the countdown.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [call]);

  // Arrival: rises 24 px from .98 (bouncy) when a call appears.
  const arrived = useRef<string | null>(null);
  useLayoutEffect(() => {
    const el = root.current;
    if (!call || !el || arrived.current === call.id) return;
    const first = arrived.current === null || !last.current;
    arrived.current = call.id;
    if (!first || reducedMotion()) return;
    el.style.opacity = "";
    const s = springEl(el, { y: 24, opacity: 0, scale: 0.98 }, { preset: "bouncy" });
    s.jump({ y: 24, opacity: 0, scale: 0.98 });
    void s.to({ y: 0, opacity: 1, scale: 1 }).then(() => {
      if (s.settled()) el.style.transform = "";
    });
  }, [call]);

  // Answering: the card's height animates (FLIP, smooth) over the page; its own window follows by its size.
  const prevRect = useRef<DOMRect | null>(null);
  const shape = call ? (call.state === "ringing" ? "ringing" : "call") : "none";
  const lastShape = useRef(shape);
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    if (lastShape.current !== shape && prevRect.current && !p.window && shape !== "none") void flip(el, prevRect.current, { preset: "smooth" });
    lastShape.current = shape;
    prevRect.current = el.getBoundingClientRect();
  });

  // Its own window takes the card's height, keeping its bottom edge.
  const onHeight = p.onHeight;
  useLayoutEffect(() => {
    const el = root.current;
    if (!el || !onHeight) return;
    const ro = new ResizeObserver(() => onHeight(el.offsetHeight));
    ro.observe(el);
    onHeight(el.offsetHeight);
    return () => ro.disconnect();
  }, [onHeight, shown?.id]);

  if (!shown) return null;
  const c = shown;
  const drawn = phone ?? ended?.phone ?? null;
  const name = drawn?.name ?? "your phone";
  const sim = simWords(sims, c.sim);
  const ringing = !ended && c.state === "ringing";
  const dialing = !ended && c.state === "dialing";
  const who = callerName(c.contact_name, c.number);
  const sub = c.contact_name?.trim() ? (c.number ?? "") : c.number ? "Not in your contacts" : "";
  const ready = sound.state === "ready" && sound.connected;
  const heard = heardOn(sound, lineCall, c);
  const muted = lineCall?.muted ?? c.muted === true;
  const dur = callDuration(c, now);
  const kind = ringing ? `Incoming call · ${name}` : dialing ? `Calling · ${name}` : `On a call · ${name}`;

  const act = async (a: CallAction) => {
    setBusy(a);
    setNote(null);
    if (a === "decline") declined.current = c.id;
    try {
      await p.onAction(c, a);
    } catch (err) {
      if (a === "decline") declined.current = null;
      setNote({ text: errorMessage(err), bad: true });
    } finally {
      setBusy(null);
    }
  };
  const route = async (to: "pc" | "phone") => {
    if (to === heard) return;
    setBusy("route");
    try {
      await p.onRoute(c, to);
      setNote({ text: to === "pc" ? "You hear the call on this PC" : `You hear the call on ${name}` });
    } catch (err) {
      setNote({ text: errorMessage(err), bad: true });
    } finally {
      setBusy(null);
    }
  };

  const face = ringing ? ({ mode: "call", who } as const) : ({ mode: "incall", who, dur: dialing ? "" : dur } as const);
  return (
    <section ref={root} className={`callwin callwin--${ringing ? "ringing" : dialing ? "dialing" : "active"}${p.window ? " callwin--window" : ""}`} role="alertdialog" aria-live="assertive" aria-labelledby="cw-n">
      <div className="cw-top">
        <DrawnPhone phone={drawn ?? GENERIC_PHONE} ctx={face} rocking={ringing && !silenced} />
        <div className="cw-who">
          <span className="cw-k">
            {kind}
            {sim ? ` · ${sim}` : ""}
          </span>
          <b id="cw-n">{who}</b>
          <span>
            {ringing || dialing ? (
              sub || " "
            ) : (
              <>
                <span className="tnum">{dur || "0:00"}</span>
                {muted ? " · Muted" : ""}
              </>
            )}
          </span>
        </div>
        {ringing || ended ? null : (
          <button className="pw-ib cw-min" type="button" aria-label={`Open ${name}’s calls in AxiHub`} title="Open in AxiHub" onClick={() => p.onOpen(c)}>
            <Icon name="popout" size={15} />
          </button>
        )}
      </div>
      {ended ? (
        <div className="cw-acts">
          <p className="cw-ended" role="status">
            {ended.text}
          </p>
        </div>
      ) : ringing ? (
        <>
          <div className="cw-acts">
            <button className="btn cw-end" type="button" disabled={!!busy} onClick={() => void act("decline")}>
              <Icon name="hangup" size={18} />
              Decline
            </button>
            <button className="btn btn--sunk" type="button" aria-pressed={silenced} disabled={silenced || !!busy} onClick={() => void act("silence")}>
              <Icon name="belloff" size={18} />
              {silenced ? "Silenced" : "Silence"}
            </button>
            <button className="btn btn--primary" type="button" disabled={!!busy} onClick={() => void act("answer")}>
              {busy === "answer" ? <span className="spin" aria-hidden="true" /> : <Icon name="call" size={18} />}
              {ready ? "Answer" : "Answer on phone"}
            </button>
          </div>
          {note ? (
            <p className={`cw-note${note.bad ? " bad" : ""}`} role={note.bad ? "alert" : "status"}>
              {note.text}
            </p>
          ) : sound.state === "none" ? (
            <p className="cw-note">This PC can’t carry call sound. You’ll talk on {name}.</p>
          ) : !ready && sound.state !== "loading" ? (
            <p className="cw-note">
              Sound stays on {name}.{" "}
              <button className="lnk" type="button" onClick={() => p.onSetup(c)}>
                Talk through this PC
              </button>
            </p>
          ) : null}
        </>
      ) : (
        <>
          <div className="cw-sound">
            {canRoute && !dialing ? (
              <>
                <span className="cw-sl" id="cw-hear">
                  Hear it on
                </span>
                <span className="seg3 cw-seg" role="radiogroup" aria-labelledby="cw-hear">
                  <button type="button" role="radio" aria-checked={heard === "pc"} disabled={busy === "route"} onClick={() => void route("pc")}>
                    <Icon name="screen" size={15} />
                    This PC
                  </button>
                  <button type="button" role="radio" aria-checked={heard === "phone"} disabled={busy === "route"} onClick={() => void route("phone")}>
                    <Icon name="phone" size={15} />
                    The phone
                  </button>
                </span>
              </>
            ) : (
              <span className="cw-where">
                <Icon name={heard === "pc" ? "screen" : "phone"} size={16} />
                {heard === "pc" ? "You’re talking through this PC" : `You’re talking on ${name}`}
              </span>
            )}
          </div>
          <div className="cw-acts cw-acts--call">
            <button className="btn btn--sunk cw-tg" type="button" aria-pressed={muted} disabled={dialing || !!busy} onClick={() => void act(muted ? "unmute" : "mute")}>
              <Icon name={muted ? "micoff" : "mic"} size={18} />
              {muted ? "Unmute" : "Mute"}
            </button>
            <button className="btn cw-end cw-hang" type="button" disabled={!!busy} onClick={() => void act("hang_up")}>
              <Icon name="hangup" size={18} />
              {dialing ? "Cancel" : "Hang up"}
            </button>
          </div>
          {note ? (
            <p className={`cw-note${note.bad ? " bad" : ""}`} role={note.bad ? "alert" : "status"}>
              {note.text}
            </p>
          ) : null}
        </>
      )}
    </section>
  );
}
