/**
 * The Calls paper (spec/phase3.md 3.3): the call in progress as a banner, the one-time "Talk through this PC"
 * setup (3.5), the phone's recent calls, and the dial pad.
 *
 * Opening it marks the phone's missed calls as seen, and the small call window steps aside while it shows (the
 * banner carries the call; a ringing call still shows there). Calls are placed and controlled through the shell
 * (`call_dial`, `call_control`), which takes the phone line when this PC carries the phone's calls, so the sound
 * comes here, and the phone's AxiHub otherwise.
 */
import { useCallback, useEffect, useMemo, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { errorMessage, type CallRecord } from "../../../api/contract";
import { useNav } from "../../../app/nav";
import { callDuration, callerName, callSoundState, canDial, cleanDial, dialSuggestions, digitsOf, heardOn, isDialable, kindLine, knownPeople, lineCallFor, mainCall, type CallSound } from "../../../lib/calls";
import { availability } from "../../../lib/features";
import { dayHeading, formatClock } from "../../../lib/format";
import { useNow } from "../../../lib/useNow";
import { reducedMotion, springEl } from "../../../motion/spring";
import { useHub, useHubContext } from "../../../state/hub";
import type { DeskDevice } from "../../../tabletop/deskDevice";
import { Device } from "../../../tabletop/Device";
import { Face } from "../../../tabletop/Face";
import { measure } from "../../../tabletop/models";
import { useDesk } from "../../../tabletop/useDesk";
import { Btn, IBtn, Seg3 } from "../../../ui/controls";
import { Icon } from "../../../ui/icons";
import { useToast } from "../../../ui/Toasts";
import { Avatar } from "../../calls/Avatar";
import { useCallAudio } from "../../calls/useCallAudio";
import { openPaper } from "../DevicePage";
import "../../../styles/p3-calls.css";

const PAGE = 50;

/** Review hooks (mock only): the paper opens with this filter or typed number once. */
export const callsReview: { filter: "all" | "missed" | null; dial: string | null } = { filter: null, dial: null };

/** Text a number: its conversation on the Messages paper, or a new message. */
export function useTextNumber(d: DeskDevice) {
  const { go } = useNav();
  const threads = useHub((s) => s.smsThreads[d.id]);
  const self = useHub((s) => s.self);
  const canText = !!d.paired && (availability(self, d.paired, "sms").state === "ready" || availability(self, d.paired, "sms").state === "off");
  const text = useCallback(
    (number: string | null) => {
      const n = digitsOf(number);
      const t = (threads ?? []).find((x) => x.addresses.some((a) => digitsOf(a) === n) || digitsOf(x.last.address) === n);
      openPaper(go, d.id, "messages", t ? { thread: t.thread } : { compose: true });
    },
    [threads, go, d.id],
  );
  return canText ? text : null;
}

/** Places a call from the phone, with a toast when it cannot. */
export function useDial(d: DeskDevice) {
  const { api } = useHubContext();
  const toast = useToast();
  return useCallback(
    async (number: string, sim: number | null) => {
      try {
        await api.call_dial(d.id, number, sim);
        return true;
      } catch (err) {
        toast({ bad: true, icon: "warn", title: `${d.name} didn’t place the call`, text: errorMessage(err), wrap: true });
        return false;
      }
    },
    [api, d.id, d.name, toast],
  );
}

export function CallsPaper({ d }: { d: DeskDevice }) {
  const { store, shell } = useHubContext();
  const audio = useCallAudio(shell, true);
  const sound = callSoundState(audio, d.id, d.name);

  // The missed calls are seen while this paper is open; the small call window steps aside meanwhile.
  const history = useHub((s) => s.callHistory[d.id]);
  useEffect(() => {
    store.markCallsSeen(d.id);
  }, [store, d.id, history]);
  useEffect(() => {
    void shell.callWindowSuppressed(d.id).catch(() => {});
    return () => void shell.callWindowSuppressed(null).catch(() => {});
  }, [shell, d.id]);

  return (
    <div className="callsws">
      <CallBanner d={d} sound={sound} />
      <SoundCard d={d} sound={sound} />
      <div className="calls-grid">
        <RecentCalls d={d} />
        <DialPad d={d} sound={sound} />
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- the call in progress

function CallBanner({ d, sound }: { d: DeskDevice; sound: CallSound }) {
  const { api, shell } = useHubContext();
  const toast = useToast();
  const calls = useHub((s) => s.calls[d.id]);
  const audio = useCallAudio(shell);
  const now = useNow(1000);
  const [busy, setBusy] = useState(false);
  const c = mainCall(calls);
  if (!c || c.state === "ringing") return null;
  const line = lineCallFor(audio, sound.state === "ready" ? sound.phoneId : null, c.number);
  const muted = line?.muted ?? c.muted === true;
  const heard = heardOn(sound, line, c);
  const who = callerName(c.contact_name, c.number);
  const act = async (a: "mute" | "unmute" | "hang_up") => {
    setBusy(true);
    try {
      await api.call_control(d.id, c.id, a);
    } catch (err) {
      toast({ bad: true, icon: "warn", title: a === "hang_up" ? "The call didn’t end" : "That didn’t work", text: errorMessage(err), wrap: true });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="cbanner" role="status">
      <Avatar name={c.contact_name} />
      <span className="ovt">
        <b>{who}</b>
        <span>
          {c.state === "dialing" ? (
            `Calling from ${d.name}…`
          ) : (
            <>
              On a call · <span className="tnum">{callDuration(c, now) || "0:00"}</span>
              {muted ? " · Muted" : ""} · Sound {heard === "pc" ? "on this PC" : "on the phone"}
            </>
          )}
        </span>
      </span>
      <Btn size="sm" icon={muted ? "micoff" : "mic"} aria-pressed={muted} disabled={busy || c.state === "dialing"} onClick={() => void act(muted ? "unmute" : "mute")}>
        {muted ? "Unmute" : "Mute"}
      </Btn>
      <Btn size="sm" className="cw-end" icon="hangup" disabled={busy} onClick={() => void act("hang_up")}>
        {c.state === "dialing" ? "Cancel" : "Hang up"}
      </Btn>
    </div>
  );
}

// ---------------------------------------------------------------- talk through this PC (3.5)

function SmallDevice({ d, k }: { d: DeskDevice; k: number }) {
  const desk = useDesk();
  const g = measure(d, k);
  return <Device device={d} k={k} face={<Face d={d} data={desk.face(d.id)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />;
}

function SoundCard({ d, sound }: { d: DeskDevice; sound: CallSound }) {
  const { shell } = useHubContext();
  const desk = useDesk();
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  if (sound.state === "none")
    return (
      <section className="card csetup csetup--none" aria-labelledby="cs-h">
        <span className="cs-ic">
          <Icon name="bt" size={22} />
        </span>
        <div>
          <h2 id="cs-h">Call sound stays on the phone</h2>
          <p>
            {sound.reason} You can still answer on the phone, decline and silence calls from here, and see who is calling.
          </p>
        </div>
      </section>
    );
  if (sound.state !== "setup-1" && sound.state !== "setup-2") return null;
  const step = sound.state === "setup-1" ? 1 : 2;
  const reason = err ?? (sound.state === "setup-2" ? sound.reason : null);
  const ask = async () => {
    setBusy(true);
    setErr(null);
    try {
      await shell.callAudioSetup(d.id, sound.state === "setup-2" ? sound.phoneId : null);
      toast({ icon: "check", title: "Calls ring here now", text: `You talk through this PC. Move the sound to ${d.name} any time during a call.`, wrap: true, timeout: 4500 });
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const stepItem = (n: number, title: string, sub: string, act: React.ReactNode) => (
    <li key={n} className={step > n ? "done" : step === n ? "cur" : undefined}>
      <span className="n">{step > n ? <Icon name="check" size={15} /> : n}</span>
      <span className="t">
        <b>{title}</b>
        <span>{step > n ? "Done" : sub}</span>
      </span>
      {step === n ? act : null}
    </li>
  );
  return (
    <section className="card csetup" aria-labelledby="cs-h">
      <div className="cs-pic" aria-hidden="true">
        {desk.self ? <SmallDevice d={desk.self} k={7} /> : null}
        <span className="cs-link">
          <Icon name="bt" size={18} />
        </span>
        <SmallDevice d={d} k={7} />
      </div>
      <div className="cs-body">
        <h2 id="cs-h">Talk through this PC</h2>
        <p>Answer {d.name}’s calls here and hear them in this PC’s speakers or headset. Windows needs two things, once.</p>
        <ol className="steps">
          {stepItem(
            1,
            `Connect ${d.name} over Bluetooth`,
            "In Windows Settings › Bluetooth & devices › Add device.",
            <Btn size="sm" onClick={() => void shell.openBluetoothSettings().catch((e) => setErr(errorMessage(e)))}>
              Open Bluetooth settings
            </Btn>,
          )}
          {stepItem(
            2,
            "Let AxiHub use the phone line",
            "Windows asks you once. Choose Yes.",
            <Btn size="sm" kind="primary" busy={busy} onClick={() => void ask()}>
              Ask Windows
            </Btn>,
          )}
        </ol>
        {reason ? (
          <p className="cs-err" role="alert">
            <Icon name="warn" size={15} />
            {reason}
          </p>
        ) : null}
        <Btn size="sm" kind="quiet" onClick={() => void shell.callAudioDecline(d.id).catch(() => {})}>
          Not now: answer on the phone
        </Btn>
      </div>
    </section>
  );
}

// ---------------------------------------------------------------- recent calls

function RecentCalls({ d }: { d: DeskDevice }) {
  const { api } = useHubContext();
  const version = useHub((s) => s.callHistoryVersion[d.id] ?? 0);
  const [list, setList] = useState<CallRecord[] | null>(null);
  const [more, setMore] = useState(false);
  const [filter, setFilter] = useState<"all" | "missed">(() => {
    const f = callsReview.filter;
    callsReview.filter = null;
    return f ?? "all";
  });
  const text = useTextNumber(d);
  const dial = useDial(d);
  const off = d.state !== "online";

  useEffect(() => {
    let gone = false;
    void api
      .list_call_history(d.id, null, null, PAGE, null)
      .then((l) => {
        if (gone) return;
        setList(l);
        setMore(l.length === PAGE);
      })
      .catch(() => !gone && setList([]));
    return () => {
      gone = true;
    };
  }, [api, d.id, version]);

  const loadMore = async () => {
    const lastRec = list?.[list.length - 1];
    if (!lastRec) return;
    const next = await api.list_call_history(d.id, lastRec.time, lastRec.id, PAGE, null).catch(() => [] as CallRecord[]);
    setList((cur) => [...(cur ?? []), ...next]);
    setMore(next.length === PAGE);
  };

  const missed = (list ?? []).filter((r) => r.kind === "missed").length;
  const shown = (list ?? []).filter((r) => filter === "all" || r.kind === "missed");
  const groups: { day: string; rows: CallRecord[] }[] = [];
  for (const r of shown) {
    const day = dayHeading(r.time);
    const g = groups[groups.length - 1];
    if (g && g.day === day) g.rows.push(r);
    else groups.push({ day, rows: [r] });
  }
  return (
    <section className="chist" aria-labelledby="ch-h">
      <div className="card-h">
        <h2 id="ch-h">Recent calls</h2>
        <span className="fchips" role="group" aria-label="Show">
          <button className="fchip" type="button" aria-pressed={filter === "all"} onClick={() => setFilter("all")}>
            All
          </button>
          <button className="fchip" type="button" aria-pressed={filter === "missed"} onClick={() => setFilter("missed")}>
            Missed <em>{missed}</em>
          </button>
        </span>
      </div>
      {list === null ? (
        <p className="fs-wait" role="status">
          <span className="spin" aria-hidden="true" />
          Reading {d.name}’s calls…
        </p>
      ) : !shown.length ? (
        <p className="cempty">{filter === "missed" ? "No missed calls." : `No calls from ${d.name} yet. They appear here as they happen.`}</p>
      ) : (
        groups.map((g) => (
          <div key={g.day}>
            <h3 className="cday">{g.day}</h3>
            <div className="crows">
              {g.rows.map((r) => {
                const k = kindLine(r);
                const who = callerName(r.contact_name, r.number);
                const real = isDialable(r.number);
                return (
                  <div className="crow" key={r.id}>
                    <Avatar name={r.contact_name} />
                    <span className="ovt">
                      <b>{who}</b>
                      <span className={`ck${k.missed ? " ck--missed" : ""}`}>
                        <Icon name={k.icon} size={15} />
                        {k.text}
                      </span>
                    </span>
                    <time className="tnum" dateTime={new Date(r.time).toISOString()}>
                      {formatClock(r.time)}
                    </time>
                    <span className="cacts">
                      {real ? (
                        <>
                          {text ? <IBtn icon="msg" label={`Text ${who}`} title="Text" size={18} onClick={() => text(r.number)} /> : null}
                          <IBtn icon="call" label={`Call ${who}`} title={off ? `${d.name} is asleep: calling needs it awake` : "Call"} size={18} disabled={off} onClick={() => void dial(r.number!, r.sim)} />
                        </>
                      ) : null}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        ))
      )}
      {more && filter === "all" ? (
        <Btn size="sm" kind="quiet" className="loadmore" onClick={() => void loadMore()}>
          Show older calls
        </Btn>
      ) : null}
      <p className="cfoot">From {d.name}’s call log. Each of your devices keeps its own copy.</p>
    </section>
  );
}

// ---------------------------------------------------------------- the dial pad

const KEYS: [string, string][] = [
  ["1", ""],
  ["2", "ABC"],
  ["3", "DEF"],
  ["4", "GHI"],
  ["5", "JKL"],
  ["6", "MNO"],
  ["7", "PQRS"],
  ["8", "TUV"],
  ["9", "WXYZ"],
  ["*", ""],
  ["0", "+"],
  ["#", ""],
];

function DialPad({ d, sound }: { d: DeskDevice; sound: CallSound }) {
  const history = useHub((s) => s.callHistory[d.id]);
  const threads = useHub((s) => s.smsThreads[d.id]);
  const sims = useHub((s) => s.sims[d.id]);
  const [value, setValue] = useState(() => {
    const v = callsReview.dial;
    callsReview.dial = null;
    return v ?? "";
  });
  const [sim, setSim] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const dial = useDial(d);
  const off = d.state !== "online";
  const people = useMemo(() => knownPeople(history, threads), [history, threads]);
  const sugs = dialSuggestions(value, people);
  const twoSims = (sims?.length ?? 0) > 1;
  const simNow = sim ?? sims?.[0]?.slot ?? null;
  const ok = canDial(value) && !off;

  const call = useCallback(async () => {
    if (!canDial(value) || off || busy) return;
    setBusy(true);
    if (await dial(value.trim(), twoSims ? simNow : null)) setValue("");
    setBusy(false);
  }, [value, off, busy, dial, twoSims, simNow]);

  // Typing digits anywhere on the page fills the field (not into another field); Enter calls.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || e.defaultPrevented) return;
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "CANVAS" || t.isContentEditable)) return;
      if (document.querySelector(".scrim, .menu")) return;
      if (/^[\d*#+]$/.test(e.key)) {
        e.preventDefault();
        setValue((v) => cleanDial(v + e.key));
      } else if (e.key === "Backspace" && value) {
        e.preventDefault();
        setValue((v) => v.slice(0, -1));
      } else if (e.key === "Enter" && t?.tagName !== "BUTTON" && canDial(value)) {
        e.preventDefault();
        void call();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [value, call]);

  const press = (k: string, el: HTMLElement) => {
    setValue((v) => cleanDial(v + k));
    if (!reducedMotion()) {
      const s = springEl(el, { scale: 0.92 }, { preset: "bouncy" });
      s.jump({ scale: 0.92 });
      void s.to({ scale: 1 });
    }
  };
  const onField = (e: ReactKeyboardEvent<HTMLInputElement>) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    if (canDial(value)) void call();
    else if (sugs.length === 1) setValue(sugs[0]!.number);
  };
  const note = off ? `${d.name} is asleep. Calling needs it awake.` : sound.state === "ready" ? `${d.name} places the call. You talk through this PC.` : `${d.name} places the call. You talk on the phone.`;
  return (
    <section className="dial" aria-labelledby="dp-h">
      <h2 id="dp-h" className="vh">
        Dial a number
      </h2>
      <div className="dnum">
        <input className="dnum-in tnum" value={value} placeholder="Name or number" aria-label="Number to call" autoComplete="off" onChange={(e) => setValue(e.target.value.slice(0, 40))} onKeyDown={onField} />
        <IBtn icon="backsp" label="Delete last digit" disabled={!value} onClick={() => setValue((v) => v.slice(0, -1))} />
      </div>
      {sugs.length ? (
        <div className="dsug">
          {sugs.map((p) => (
            <button key={p.number} className="sug sug--sm" type="button" onClick={() => setValue(p.number)}>
              <Avatar name={p.name} />
              <span className="ovt">
                <b>{p.name}</b>
                <span>{p.number}</span>
              </span>
            </button>
          ))}
        </div>
      ) : null}
      <div className="keys" role="group" aria-label="Dial pad">
        {KEYS.map(([k, l]) => (
          <button key={k} className="key" type="button" aria-label={l ? `${k} ${l}` : k} onClick={(e) => press(k, e.currentTarget)}>
            <b>{k}</b>
            <small>{l || " "}</small>
          </button>
        ))}
      </div>
      {twoSims ? (
        <div className="newsim newsim--dial">
          <span>Call from</span>
          <Seg3 label="Call from which SIM" value={String(simNow)} options={sims!.map((s) => ({ value: String(s.slot), label: s.label }))} onChange={(v) => setSim(Number(v))} />
        </div>
      ) : null}
      <Btn kind="primary" size="lg" className="dcall" icon="call" busy={busy} disabled={!ok} why={off ? `${d.name} is asleep: calling needs it awake` : "Type a number first"} onClick={() => void call()}>
        Call
      </Btn>
      <p className="dnote">{note}</p>
    </section>
  );
}
