/**
 * Adding a device (DESIGN.md 7.4; desktop-more.md "Nothing found while adding"): the desk again. Computers
 * found on the network arrive as ghosts standing on the desk, each with a Pair pill; a card on the wall offers
 * the QR code for phones and tablets, and takes a code pasted from another computer. Choosing a ghost lifts it
 * and raises the code card: the six digits rise in one by one, Codes match / They don't match, and the
 * expiry drains. Paired: the ghost becomes the solid device and settles. While this page shows, pairing is
 * open (other devices may ask to pair, and each one is confirmed).
 */
import QRCode from "qrcode";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { errorMessage, isTerminalStage, PAIRING_SESSION_TIMEOUT_MS, type DeviceType, type PairingOffer, type PairingSession } from "../../api/contract";
import { useNav } from "../../app/nav";
import { pairableNearby } from "../../lib/devices";
import { formatCountdown, normaliseToken, sentence } from "../../lib/format";
import { useNow } from "../../lib/useNow";
import { reducedMotion, springEl } from "../../motion/spring";
import { useHub, useHubContext } from "../../state/hub";
import { sessionList } from "../../state/store";
import { Device } from "../../tabletop/Device";
import { deskDeviceOf, NO_FACE_DATA } from "../../tabletop/deskDevice";
import { Face } from "../../tabletop/Face";
import { measure } from "../../tabletop/models";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";

const NOTHING_AFTER_MS = 20_000;

export function PairPage() {
  const { api, store } = useHubContext();
  const { go } = useNav();
  const toast = useToast();
  const nearby = useHub((s) => s.nearby);
  const sessions = useHub((s) => s.sessions);
  const paired = useHub((s) => s.paired);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const [mountedAt] = useState(() => Date.now());
  const now = useNow(1000);
  const bodyRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const el = bodyRef.current;
    if (!el) return;
    const m = () => setSize({ w: el.clientWidth, h: el.clientHeight });
    m();
    const ro = new ResizeObserver(m);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Pairing is open only while this page shows.
  useEffect(() => {
    store.setPairingOpen(true).catch((err) => toast({ bad: true, icon: "warn", title: "Pairing couldn’t open", text: errorMessage(err) }));
    return () => {
      void store.setPairingOpen(false).catch(() => {});
    };
  }, [store, toast]);

  // Coming back while an outgoing pairing still runs shows it again.
  const running = useMemo(
    () =>
      sessionList(sessions)
        .filter((e) => e.session.direction === "outgoing" && !isTerminalStage(e.session.stage))
        .at(-1)?.session.session_id ?? null,
    [sessions],
  );
  if (!sessionId && running) setSessionId(running);
  const session: PairingSession | null = sessionId ? (sessions[sessionId]?.session ?? null) : null;

  const list = pairableNearby(
    nearby,
    sessionList(sessions).map((e) => e.session),
  );
  const nothing = !session && list.length === 0 && now - mountedAt > NOTHING_AFTER_MS;

  const started = (s: PairingSession) => {
    store.trackSession(s);
    setSessionId(s.session_id);
  };
  const pair = async (id: string) => {
    setPending(id);
    try {
      started(await api.pair_with_nearby(id));
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Pairing didn’t start", text: errorMessage(err), wrap: true });
    } finally {
      setPending(null);
    }
  };
  const done = useCallback(() => {
    if (sessionId) store.dismissSession(sessionId);
    setSessionId(null);
  }, [sessionId, store]);

  const W = size?.w ?? 1000;
  const H = size?.h ?? 600;
  const narrow = W < 760;
  // The code card needs room beside the ghost; otherwise it stands under it.
  const cardBelow = W < 1000;
  const k0 = Math.min(W < 640 ? 9 : 15, H / 30);
  const horizon = H * (narrow ? 0.42 : 0.6);

  // The ghosts: every pairable device, or the one being paired.
  const peerType: DeviceType | null = session?.peer.device_type ?? null;
  const ghosts: { id: string; name: string; kind: DeviceType; sub: string }[] = session
    ? [{ id: session.peer.id, name: session.peer.name, kind: peerType ?? "laptop", sub: session.method === "code" ? "Comparing codes" : "With a pairing code" }]
    : list.map((n) => ({ id: n.id, name: n.name, kind: n.device_type, sub: n.platform ? `${n.platform === "windows" ? "Windows" : n.platform === "linux" ? "Linux" : "Android"}` : n.device_type === "phone" || n.device_type === "tablet" ? n.device_type : "Computer" }));
  // Ghosts stand side by side from the left, 64 px apart, smaller when they would not fit.
  const natural = ghosts.reduce((a, n) => a + measure({ kind: n.kind, model: null }, 1).w, 0);
  const k = ghosts.length && !session ? Math.min(k0, (W - 48 - (ghosts.length - 1) * 64) / Math.max(1, natural)) : k0;
  const lefts: number[] = [];
  ghosts.reduce((x, n) => {
    lefts.push(x);
    return x + measure({ kind: n.kind, model: null }, k).w + 64;
  }, narrow ? 24 : Math.max(40, W * 0.08));

  return (
    <section className="page pair" aria-labelledby="pa-h">
      <div className="pair-head">
        <button className="backlink" type="button" onClick={() => go({ view: "home" })}>
          <Icon name="back" size={18} />
          All devices
        </button>
        <h1 id="pa-h" className="h-display">
          Add a device
        </h1>
        <p role="status">
          {session?.stage === "paired" ? (
            <>
              <Icon name="check" size={18} />
              Paired. It reconnects by itself from now on.
            </>
          ) : nothing ? (
            <>
              <span className="spin" aria-hidden="true" />
              Still looking on this network. Nothing has answered in 20 seconds.
            </>
          ) : (
            <>
              <span className="spin" aria-hidden="true" />
              Open AxiHub on the other device. Computers on this network appear here.
            </>
          )}
        </p>
      </div>
      <div className="pair-body" ref={bodyRef}>
        <div className="scene-wall" aria-hidden="true" />
        <div className="scene-desk" aria-hidden="true" style={{ top: horizon }} />
        {!session ? <OfferCard narrow={narrow} W={W} onStarted={started} nothing={nothing} /> : null}
        {ghosts.map((n, gi) => {
          const solid = session?.stage === "paired";
          const realPaired = solid ? paired.find((p) => p.id === n.id) : undefined;
          const dd = realPaired ? deskDeviceOf(realPaired, null) : { id: n.id, kind: n.kind, model: null, state: "online" as const, name: n.name };
          const g = measure(dd, k);
          const left = session ? (cardBelow ? (W - g.w) / 2 : W * 0.24 - g.w / 2) : lefts[gi]!;
          return (
            <Ghost
              key={n.id}
              left={left}
              top={horizon + 14 - g.h}
              g={g}
              k={k}
              dd={dd}
              solid={solid}
              realPaired={!!realPaired}
              name={n.name}
              sub={solid ? "Paired" : n.sub}
              showPill={!session}
              busy={pending === n.id}
              onPick={() => !session && !pending && void pair(n.id)}
            />
          );
        })}
        {session ? <CodeCard session={session} narrow={cardBelow} W={W} H={H} horizon={horizon} onDone={done} /> : null}
        {nothing ? <NothingFound narrow={narrow} W={W} /> : null}
      </div>
    </section>
  );
}

function Ghost({ left, top, g, k, dd, solid, realPaired, name, sub, showPill, busy, onPick }: { left: number; top: number; g: ReturnType<typeof measure>; k: number; dd: Parameters<typeof Device>[0]["device"] & { name: string }; solid: boolean; realPaired: boolean; name: string; sub: string; showPill: boolean; busy: boolean; onPick: () => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const body = useRef<HTMLDivElement>(null);
  // Arrival: a found device drops onto the desk (bouncy).
  useLayoutEffect(() => {
    if (!ref.current || reducedMotion()) return;
    const s = springEl(ref.current, { y: -18, opacity: 0 }, { preset: "bouncy" });
    s.jump({ y: -18, opacity: 0 });
    void s.to({ y: 0, opacity: 1 });
  }, []);
  // Paired: the ghost becomes the solid device and settles.
  useLayoutEffect(() => {
    if (!solid || !body.current || reducedMotion()) return;
    const s = springEl(body.current, { y: -20 }, { preset: "bouncy" });
    s.jump({ y: -20 });
    void s.to({ y: 0 });
  }, [solid]);
  return (
    <button ref={ref} className={`ghostslot${busy ? " is-busy" : ""}`} type="button" aria-label={solid ? `${name}, paired` : `Pair with ${name}, ${sub}`} style={{ left, top, width: g.w, height: g.h }} onClick={onPick} disabled={solid}>
      {solid ? (
        <Device device={dd} k={k} bodyRef={body} face={realPaired ? <Face d={dd as never} data={NO_FACE_DATA} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} /> : <div className="face face--m face--port"><div className="ft-center"><Icon name="check" size="1.6em" stroke={2} /><span className="ft-word">Paired</span></div></div>} />
      ) : (
        <Device device={dd} k={k} ghost />
      )}
      <div className="plate" style={{ left: g.w / 2, top: g.h + 16, ["--pw" as string]: "260px" }}>
        <span className="nm">{name}</span>
        <span className="st">
          {solid ? <span className="dotlive" aria-hidden="true" /> : null}
          {sub}
        </span>
        {showPill ? (
          <span className="pairpill">
            {busy ? <span className="spin" aria-hidden="true" /> : <Icon name="plus" size={16} stroke={2} />}
            Pair
          </span>
        ) : null}
      </div>
    </button>
  );
}

function OfferCard({ narrow, W, onStarted, nothing }: { narrow: boolean; W: number; onStarted: (s: PairingSession) => void; nothing: boolean }) {
  const { api, store } = useHubContext();
  const now = useNow(1000);
  const [offer, setOffer] = useState<PairingOffer | null>(null);
  const [svg, setSvg] = useState<string | null>(null);
  const [used, setUsed] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [paste, setPaste] = useState("");
  const [busy, setBusy] = useState(false);
  const make = useCallback(async () => {
    try {
      const o = await api.create_pairing_offer();
      const s = await QRCode.toString(o.token, { type: "svg", margin: 0, errorCorrectionLevel: "M", color: { dark: "#111111", light: "#00000000" } });
      setOffer(o);
      setSvg(s);
      setUsed(false);
      setErr(null);
    } catch (e) {
      setErr(errorMessage(e));
    }
  }, [api]);
  useEffect(() => {
    let live = true;
    api
      .create_pairing_offer()
      .then(async (o) => {
        const s = await QRCode.toString(o.token, { type: "svg", margin: 0, errorCorrectionLevel: "M", color: { dark: "#111111", light: "#00000000" } });
        if (!live) return;
        setOffer(o);
        setSvg(s);
      })
      .catch((e) => live && setErr(errorMessage(e)));
    return () => {
      live = false;
      void api.cancel_pairing_offer().catch(() => {});
    };
  }, [api]);
  useEffect(
    () =>
      store.onSession((s) => {
        if (s.direction === "incoming" && s.method === "token" && s.stage !== "connecting") setUsed(true);
      }),
    [store],
  );
  const left = offer ? offer.expires_at - now : 0;
  const expired = (!!offer && left <= 0) || used;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const token = normaliseToken(paste);
    if (!token) return setErr("Paste the pairing code from the other computer first.");
    setBusy(true);
    setErr(null);
    try {
      onStarted(await api.accept_pairing_token(token));
      setPaste("");
    } catch (e2) {
      setErr(errorMessage(e2));
    } finally {
      setBusy(false);
    }
  };
  const style = narrow ? { left: 16, right: 16, bottom: nothing ? undefined : 16, top: nothing ? 12 : undefined, width: "auto" } : { right: 40, top: 24 };
  void W;
  return (
    <div className="qrcard" style={style}>
      <div className="qr" role="img" aria-label="QR code with this PC’s pairing code">
        {svg && !expired ? <span style={{ display: "contents" }} dangerouslySetInnerHTML={{ __html: svg }} /> : <Icon name="qr" size={48} />}
      </div>
      <div>
        <h2>Adding a phone or tablet?</h2>
        <p>
          Open AxiHub on it, tap <b>Add a device</b> and point the camera at this code.
        </p>
      </div>
      <p className="exp tnum">
        {expired ? (
          <>
            {used ? "This code was used." : "This code expired."}{" "}
            <button className="lnk" type="button" onClick={() => void make()}>
              New code
            </button>
          </>
        ) : offer ? (
          <>Expires in {formatCountdown(left)}</>
        ) : null}
      </p>
      <form className="paste" onSubmit={(e) => void submit(e)}>
        <input className="field" value={paste} onChange={(e) => setPaste(e.target.value)} placeholder="Or paste a code from another computer" aria-label="Pairing code from another computer" spellCheck={false} autoComplete="off" />
        <Btn type="submit" size="sm" busy={busy} disabled={!paste.trim()}>
          Pair
        </Btn>
      </form>
      {err ? (
        <p className="fielderr" role="alert" style={{ gridColumn: "1 / -1", margin: 0 }}>
          {err}
        </p>
      ) : null}
    </div>
  );
}

function CodeCard({ session, narrow, W, H, horizon, onDone }: { session: PairingSession; narrow: boolean; W: number; H: number; horizon: number; onDone: () => void }) {
  const { api } = useHubContext();
  const { go } = useNav();
  const now = useNow(1000);
  const [answering, setAnswering] = useState<"yes" | "no" | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const card = useRef<HTMLDivElement>(null);
  const peer = session.peer.name;
  const ended = session.stage === "declined" || session.stage === "failed" || session.stage === "expired";

  useEffect(() => {
    if (session.stage === "cancelled") onDone();
  }, [session.stage, onDone]);

  // The card rises 14 px; the digits rise in one by one, 55 ms apart (bouncy).
  const showing = session.stage === "awaiting_confirmation" && !!session.code;
  useLayoutEffect(() => {
    const c = card.current;
    if (!c || reducedMotion()) return;
    const s = springEl(c, { y: 14, opacity: 0, scale: 0.98 }, { preset: "smooth" });
    s.jump({ y: 14, opacity: 0, scale: 0.98 });
    void s.to({ y: 0, opacity: 1, scale: 1 });
  }, [session.session_id]);
  useLayoutEffect(() => {
    const c = card.current;
    if (!c || !showing || reducedMotion()) return;
    c.querySelectorAll<HTMLElement>(".code span:not(.gap)").forEach((sp, i) => {
      sp.style.opacity = "0";
      window.setTimeout(() => {
        const s = springEl(sp, { y: 16, opacity: 0 }, { preset: "bouncy" });
        s.jump({ y: 16, opacity: 0 });
        void s.to({ y: 0, opacity: 1 });
      }, 60 + i * 55);
    });
  }, [showing]);

  const answer = async (accept: boolean) => {
    setAnswering(accept ? "yes" : "no");
    setErr(null);
    try {
      await api.confirm_pairing(session.session_id, accept);
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setAnswering(null);
    }
  };
  const cancel = () => void api.cancel_pairing(session.session_id).catch(() => onDone());
  const style = narrow ? { left: 16, right: 16, width: "auto", top: Math.min(horizon + 110, H - 320) } : { left: W * 0.5, top: Math.max(16, H * 0.18) };
  const left = session.expires_at - now;
  const digits = (session.code ?? "").replace(/\D/g, "");

  if (ended) {
    const refused = session.stage === "declined";
    const title = session.stage === "expired" ? "The code expired" : refused ? (session.error?.startsWith("cancelled") ? `${peer} cancelled` : session.error ? `${peer} said no` : "Not paired") : `Couldn’t reach ${peer}`;
    const text =
      session.stage === "expired"
        ? "Codes last a short while. Start again and compare the new code on both devices."
        : refused
          ? session.error
            ? `Someone chose They don’t match or Decline on it. If that was a mistake, start again.`
            : "You said the codes didn’t match, so nothing was shared with that device."
          : session.error
            ? `${sentence(session.error)} It may have gone to sleep or left the network. Wake it, keep AxiHub open on it, and try again.`
            : "It may have gone to sleep or left the network. Wake it, keep AxiHub open on it, and try again.";
    return (
      <Dialog
        open
        title={title}
        onEscape={onDone}
        actions={
          <>
            <Btn onClick={() => go({ view: "home" })}>Close</Btn>
            <Btn kind="primary" onClick={onDone}>
              Start again
            </Btn>
          </>
        }
      >
        <p>{text}</p>
      </Dialog>
    );
  }

  return (
    <div className="codecard" ref={card} role="dialog" aria-labelledby="cc-h" style={{ ...style, boxShadow: session.stage === "paired" ? "none" : undefined }}>
      {session.stage === "connecting" ? (
        <>
          <h2 id="cc-h">Reaching {peer}…</h2>
          <p style={{ marginTop: 8 }}>Keep AxiHub open on it. It shows a code to compare in a moment.</p>
        </>
      ) : session.stage === "awaiting_confirmation" ? (
        <>
          <h2 id="cc-h">Does {peer} show this code?</h2>
          {digits ? (
            <div className="code" aria-label={digits.split("").join(" ")}>
              {digits.split("").map((ch, i) => (
                <span key={i} style={i === 3 ? { marginLeft: ".4em" } : undefined}>
                  {ch}
                </span>
              ))}
            </div>
          ) : null}
          <p>Compare all six digits. If they differ, someone else may be trying to pair: choose They don’t match.</p>
          <div className="actrow">
            <Btn kind="primary" size="lg" icon="check" busy={answering === "yes"} disabled={answering !== null} onClick={() => void answer(true)}>
              Codes match
            </Btn>
            <Btn size="lg" busy={answering === "no"} disabled={answering !== null} onClick={() => void answer(false)}>
              They don’t match
            </Btn>
          </div>
        </>
      ) : session.stage === "waiting_for_peer" ? (
        <>
          <h2 id="cc-h">Now confirm on {peer}</h2>
          <p style={{ marginTop: 8 }}>{session.method === "code" ? `Accept on ${peer} when it shows the same code.` : `${peer} asks whether to pair with this PC. Accept there to finish.`}</p>
        </>
      ) : (
        <>
          <h2 id="cc-h">{peer} is on your desk</h2>
          <p style={{ marginTop: 8 }}>It can now get your files, links and clipboard, and ring when you lose it.</p>
          <div className="actrow">
            <Btn kind="primary" size="lg" onClick={() => go({ view: "home" })}>
              See your devices
            </Btn>
            <Btn size="lg" onClick={onDone}>
              Add another
            </Btn>
          </div>
        </>
      )}
      {err ? (
        <p className="fielderr" role="alert">
          {err}
        </p>
      ) : null}
      {session.stage !== "paired" ? (
        <div className="expiry">
          <span className="tnum">Expires in {formatCountdown(left)}</span>
          <span className="track">
            <i style={{ transform: `scaleX(${Math.max(0, Math.min(1, left / PAIRING_SESSION_TIMEOUT_MS))})` }} />
          </span>
          <button className="lnk" type="button" onClick={cancel}>
            Cancel
          </button>
        </div>
      ) : null}
    </div>
  );
}

function NothingFound({ narrow, W }: { narrow: boolean; W: number }) {
  const style = narrow ? { left: 16, right: 16, top: 250, width: "auto" } : W < 1180 ? { left: 40, top: 220, width: "min(560px, calc(100% - 80px))" } : { left: 40, top: 24 };
  return (
    <div className="probcard nonearby" style={style}>
      <h2 className="big">Nothing found yet</h2>
      <p>Computers running AxiHub on this network usually appear in a few seconds. One of these is usually why they don’t:</p>
      <ul>
        <li>
          <span>
            <Icon name="hub" size={16} />
          </span>
          <div>
            <b>Is AxiHub open on it?</b>
            <p>Open it and choose Add a device there too.</p>
          </div>
        </li>
        <li>
          <span>
            <Icon name="wifi" size={16} />
          </span>
          <div>
            <b>Same network?</b>
            <p>Both need the same Wi-Fi. Guest networks often stop devices from seeing each other.</p>
          </div>
        </li>
        <li>
          <span>
            <Icon name="warn" size={16} />
          </span>
          <div>
            <b>The firewall</b>
            <p>It may be blocking AxiHub on this network. Allow AxiHub on private networks. On Linux, allow AxiHub’s port in your firewall (for example with firewall-cmd or ufw).</p>
          </div>
        </li>
      </ul>
    </div>
  );
}
