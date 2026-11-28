/**
 * What arrives from other devices wherever you are (desktop-more.md "Prompts and toasts"). One rule: a decision
 * someone is waiting for gets a dialog (Escape declines); something that arrived and may need a click gets a
 * toast; everything else is the device's face.
 *
 * - Dialogs: a device asks to pair; files arrive while "Ask before saving" is on; this PC is being rung.
 * - Toasts: files saved (with "Ask me first next time"), a link, a failed transfer, a device you rang
 *   ringing, a file you sent arriving, the screen tools' notices.
 */
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { errorMessage, type PairingSession, type Transfer } from "../api/contract";
import { fx } from "../app/fx";
import { useNav } from "../app/nav";
import { pathsOf, useSend } from "../app/send";
import { pendingIncoming } from "../lib/devices";
import { formatBytes, transferName, webUrl } from "../lib/transfers";
import { useNow } from "../lib/useNow";
import { formatCountdown } from "../lib/format";
import { reducedMotion, springEl } from "../motion/spring";
import { useHub, useHubContext } from "../state/hub";
import { sessionList } from "../state/store";
import { Device } from "../tabletop/Device";
import { Face } from "../tabletop/Face";
import { fitK, measure } from "../tabletop/models";
import { useDesk } from "../tabletop/useDesk";
import { Btn, Switch } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { Icon } from "../ui/icons";
import { useDismissToast, useToast } from "../ui/Toasts";
import { FileIcon } from "./common";

export function Incoming() {
  useToasts();
  return (
    <>
      <PairingRequest />
      <FilesOffer />
      <BeingRung />
    </>
  );
}

function useToasts() {
  const { store, shell, api, screenStore, screen } = useHubContext();
  const { go } = useNav();
  const toast = useToast();
  const dismiss = useDismissToast();
  const { send } = useSend();
  const latest = useRef({ go, send });
  useEffect(() => {
    latest.current = { go, send };
  });

  useEffect(() => {
    const nameOf = (id: string) => store.getState().paired.find((d) => d.id === id)?.name ?? "A device";
    const offLink = store.onLink((l) => {
      const name = nameOf(l.device);
      const url = webUrl(l.text);
      if (url && store.getState().fileSettings?.open_links) {
        if (api.kind === "mock") void shell.openLink(l.text).catch(() => {});
        toast({ icon: "link", title: `Opened a link from ${name}`, text: url });
        return;
      }
      toast({
        icon: "link",
        title: url ? `${name} sent a link` : `${name} sent some text`,
        text: l.text.length > 140 ? `${l.text.slice(0, 140)}…` : l.text,
        timeout: 12_000,
        acts: [
          { label: "Copy", run: () => void navigator.clipboard.writeText(l.text).catch(() => {}) },
          ...(url ? [{ label: "Open", primary: true, run: () => void shell.openLink(l.text).catch((err) => toast({ bad: true, icon: "warn", title: "Couldn’t open the link", text: errorMessage(err) })) }] : []),
        ],
      });
    });
    const offT = store.onTransfer(({ transfer: t, previous }) => {
      if (previous?.state === t.state) return;
      // A copy from a device's files has its own toast on the Files paper (spec/phase3.md 5.4).
      if (t.origin === "storage") return;
      const name = nameOf(t.peer);
      const what = transferName(t);
      if (t.state === "done" && t.direction === "incoming") {
        const saved = t.saved_paths[0];
        const asked = !!previous && previous.state === "offered";
        toast({
          icon: "down",
          title: `Saved ${what} from ${name}`,
          text: store.getState().fileSettings?.receive_dir ?? formatBytes(t.bytes_total),
          timeout: 10_000,
          acts: [
            ...(asked || store.getState().fileSettings?.auto_accept === false
              ? []
              : [
                  {
                    label: "Ask me first next time",
                    run: () =>
                      void api
                        .update_file_settings({ auto_accept: false })
                        .then((s) => {
                          store.setFileSettings(s);
                          toast({ icon: "gear", title: "AxiHub will ask before saving files", text: "Change it back in Settings › Files and links.", timeout: 3500 });
                        })
                        .catch(() => {}),
                  },
                ]),
            ...(saved ? [{ label: "Show in folder", primary: true, run: () => void shell.revealPath(saved).catch(() => {}) }] : []),
          ],
        });
      } else if (t.state === "done") {
        fx.sent(t.peer, what);
        toast({ icon: "check", title: `${what} is on ${name}`, text: "It opens from the notification there.", timeout: 4500 });
      } else if (t.state === "failed") {
        const paths = t.direction === "outgoing" ? pathsOf(t.id) : null;
        const awake = store.getState().paired.find((d) => d.id === t.peer)?.state === "online";
        toast({
          bad: true,
          icon: "warn",
          wrap: true,
          timeout: 0,
          title: t.direction === "outgoing" ? `Couldn’t send ${what} to ${name}` : `Couldn’t receive ${what} from ${name}`,
          text: `${t.error ? `${t.error.charAt(0).toUpperCase()}${t.error.slice(1)}. ` : ""}${awake ? `${name} is still awake.` : `${name} is asleep.`}`,
          acts: paths && awake ? [{ label: "Retry", primary: true, run: () => void latest.current.send(t.peer, name, paths) }] : [{ label: "Transfers", run: () => latest.current.go({ view: "transfers" }) }],
        });
      } else if (t.state === "declined" && t.direction === "outgoing") {
        toast({ icon: "x", title: `${name} declined ${what}`, text: "Nothing was sent." });
      }
    });
    const offS = store.onSession((s) => {
      if (s.stage === "paired") toast({ icon: "check", title: `${s.peer.name} joined your desk`, timeout: 3500 });
    });
    const offN = screenStore.onNotice((n) => {
      const name = nameOf(n.device_id);
      if (n.kind === "worker_offer")
        toast({
          icon: "copy",
          title: `Send copies from ${name} here by themselves?`,
          text: `${name} is connected to this PC. Start its clipboard helper and what you copy there arrives here, until it restarts.`,
          wrap: true,
          timeout: 15_000,
          acts: [{ label: "Start", primary: true, run: () => void screen.workerStart(n.device_id).catch((err) => toast({ bad: true, icon: "warn", title: "It didn’t start", text: errorMessage(err) })) }],
        });
      else if (n.kind === "worker_started") toast({ icon: "copy", title: `Copies from ${name} now arrive by themselves` });
      else if (n.kind === "worker_failed") toast({ bad: true, icon: "warn", title: `Automatic clipboard from ${name} didn’t start`, text: n.message, wrap: true });
      else if (n.kind === "session_ended") toast({ bad: true, icon: "warn", title: `${name}’s screen viewer closed`, text: n.message, wrap: true, acts: [{ label: "Show", run: () => latest.current.go({ view: "device", id: n.device_id }) }] });
    });
    // A device you rang: "ringing" until it stops (here, there, or the connection drops).
    let ringing = { ...store.getState().ringing };
    const offR = store.subscribe(() => {
      const now = store.getState().ringing;
      if (now === ringing) return;
      for (const id of Object.keys(now)) {
        if (!ringing[id]) {
          const name = nameOf(id);
          toast({
            id: `ring-${id}`,
            urgent: true,
            icon: "bell",
            title: `${name} is ringing`,
            text: "Loud, even on silent",
            timeout: 0,
            acts: [{ label: "Stop", primary: true, run: () => void api.stop_ring(id).catch(() => {}) }],
          });
        }
      }
      for (const id of Object.keys(ringing)) if (!now[id]) dismiss(`ring-${id}`);
      ringing = { ...now };
    });
    return () => {
      offLink();
      offT();
      offS();
      offN();
      offR();
    };
  }, [store, shell, api, screenStore, screen, toast, dismiss]);
}

function SmallDevice({ kind, ghost, id }: { kind: "phone" | "tablet" | "laptop" | "desktop"; ghost?: boolean; id: string }) {
  const desk = useDesk();
  const real = desk.byId[id];
  const d = real ?? { id, self: false, name: "", kind, model: null, modelName: null, system: null, state: "online" as const, battery: null, network: null, path: null, rtt: null, lastSeen: null, paired: null };
  const k = fitK(d, 150, 96);
  const g = measure(d, k);
  return ghost ? <Device device={d} k={k} ghost /> : <Device device={d} k={k} face={<Face d={d} data={desk.face(d.id)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />;
}

function Code({ code }: { code: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const digits = code.replace(/\D/g, "");
  useLayoutEffect(() => {
    if (!ref.current || reducedMotion()) return;
    ref.current.querySelectorAll<HTMLElement>("span").forEach((s, i) => {
      s.style.opacity = "0";
      window.setTimeout(() => {
        const sp = springEl(s, { y: 14, opacity: 0 }, { preset: "bouncy" });
        sp.jump({ y: 14, opacity: 0 });
        void sp.to({ y: 0, opacity: 1 });
      }, 120 + i * 50);
    });
  }, [digits]);
  return (
    <div className="code" ref={ref} aria-label={digits.split("").join(" ")}>
      {digits.split("").map((c, i) => (
        <span key={i} style={i === 3 ? { marginLeft: ".4em" } : undefined}>
          {c}
        </span>
      ))}
    </div>
  );
}

/** A computer asks to pair: compare the code, or (a token from this PC's offer) just confirm. */
function PairingRequest() {
  const { api } = useHubContext();
  const sessions = useHub((s) => s.sessions);
  const now = useNow(1000);
  const [busy, setBusy] = useState<"yes" | "no" | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const req: PairingSession | null = useMemo(
    () =>
      pendingIncoming(
        sessionList(sessions)
          .map((e) => e.session)
          .filter((s) => s.expires_at > now - 1000),
      ),
    [sessions, now],
  );
  const [shown, setShown] = useState<PairingSession | null>(null);
  if (req && req.session_id !== shown?.session_id) setShown(req);
  const answer = async (yes: boolean) => {
    if (!req) return;
    setBusy(yes ? "yes" : "no");
    setErr(null);
    try {
      await api.confirm_pairing(req.session_id, yes);
    } catch (e) {
      setErr(errorMessage(e));
    } finally {
      setBusy(null);
    }
  };
  const s = req ?? shown;
  const left = s ? s.expires_at - now : 0;
  return (
    <Dialog
      open={!!req}
      title={s ? `${s.peer.name} wants to pair` : ""}
      onEscape={() => void answer(false)}
      illus={s ? <SmallDevice kind={s.peer.device_type} ghost id={s.peer.id} /> : null}
      actions={
        <>
          <Btn busy={busy === "no"} disabled={busy !== null} onClick={() => void answer(false)}>
            {s?.code ? "They don’t match" : "Decline"}
          </Btn>
          <Btn kind="primary" icon="check" busy={busy === "yes"} disabled={busy !== null} onClick={() => void answer(true)}>
            {s?.code ? "Codes match, pair" : "Pair"}
          </Btn>
        </>
      }
    >
      {s?.code ? (
        <>
          <p>Pair only if {s.peer.name} shows the same six digits.</p>
          <Code code={s.code} />
        </>
      ) : (
        <p>{s?.peer.name} used this PC’s pairing code. Pair only if you just scanned or pasted it there.</p>
      )}
      <div className="expiry">
        <span className="tnum">Expires in {formatCountdown(left)}</span>
        <span className="track">
          <i style={{ transform: `scaleX(${Math.max(0, Math.min(1, left / 90_000))})` }} />
        </span>
      </div>
      {err ? (
        <p className="fielderr" role="alert">
          {err}
        </p>
      ) : null}
    </Dialog>
  );
}

/** Files waiting for an answer (only while "Ask before saving received files" is on). */
function FilesOffer() {
  const { api, store } = useHubContext();
  const transfers = useHub((s) => s.transfers);
  const files = useHub((s) => s.fileSettings);
  const paired = useHub((s) => s.paired);
  const toast = useToast();
  const [always, setAlways] = useState(false);
  const [busy, setBusy] = useState<"yes" | "no" | null>(null);
  const offer: Transfer | undefined = useMemo(
    () =>
      Object.values(transfers)
        .filter((t) => t.direction === "incoming" && t.state === "offered")
        .sort((a, b) => a.started_at - b.started_at)[0],
    [transfers],
  );
  const [shown, setShown] = useState<Transfer | null>(null);
  if (offer && offer.id !== shown?.id) setShown(offer);
  const t = offer ?? shown;
  const d = t ? paired.find((p) => p.id === t.peer) : undefined;
  const name = d?.name ?? "A device";
  const images = t ? t.items.every((i) => /\.(jpe?g|png|heic|webp|gif)$/i.test(i.name)) : false;
  const what = !t ? "" : t.items.length === 1 ? (images ? "a photo" : "a file") : `${t.items.length} ${images ? "photos" : "files"}`;
  const answer = async (yes: boolean) => {
    if (!offer) return;
    setBusy(yes ? "yes" : "no");
    try {
      if (yes) {
        if (always) store.setFileSettings(await api.update_file_settings({ auto_accept: true }));
        await api.accept_transfer(offer.id);
        toast({ icon: "down", title: `Receiving ${what} from ${name}`, text: always ? "Files save automatically from now on. You can change this in Settings." : formatBytes(offer.bytes_total), wrap: true, timeout: 3000 });
      } else {
        await api.decline_transfer(offer.id);
        toast({ icon: "x", title: "Declined", text: `${name} was told no.`, timeout: 3000 });
      }
      setAlways(false);
    } catch (e) {
      toast({ bad: true, icon: "warn", title: yes ? "Couldn’t accept them" : "Couldn’t decline them", text: errorMessage(e) });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Dialog
      open={!!offer}
      title={t ? `${name} wants to send ${what}` : ""}
      onEscape={() => void answer(false)}
      illus={
        t ? (
          <>
            <SmallDevice kind={d?.device_type ?? "phone"} id={t.peer} />
            <span className="thumbs">
              {t.items.slice(0, 2).map((i, k) => (
                <FileIcon key={k} name={i.name} />
              ))}
            </span>
          </>
        ) : null
      }
      actions={
        <>
          <Btn busy={busy === "no"} disabled={busy !== null} onClick={() => void answer(false)}>
            Decline
          </Btn>
          <Btn kind="primary" icon="down" busy={busy === "yes"} disabled={busy !== null} onClick={() => void answer(true)}>
            Accept
          </Btn>
        </>
      }
    >
      {t ? (
        <>
          <ul className="dlg-list">
            {t.items.slice(0, 4).map((i, k) => (
              <li key={k}>
                <span>{i.name}</span>
                <span>{formatBytes(i.size)}</span>
              </li>
            ))}
            {t.items.length > 4 ? <li>and {t.items.length - 4} more</li> : null}
          </ul>
          <p>
            {formatBytes(t.bytes_total)} in all. They go to {files?.receive_dir ?? "your received-files folder"}. You asked AxiHub to check with you first.
          </p>
          <div className="dlg-check">
            <span>Save files automatically from now on</span>
            <Switch on={always} label="Save files automatically from now on" onChange={setAlways} />
          </div>
        </>
      ) : null}
    </Dialog>
  );
}

/** This PC is being rung: the shell plays the sound; Stop (or Escape) stops it. */
function BeingRung() {
  const { store, shell, api } = useHubContext();
  const ring = useHub((s) => s.incomingRing);
  const paired = useHub((s) => s.paired);
  const toast = useToast();
  const [last, setLast] = useState<string>("A device");
  const name = ring ? (paired.find((d) => d.id === ring.from)?.name ?? "A device") : last;
  if (ring && name !== last) setLast(name);
  const stop = async () => {
    try {
      await shell.stopLocalRing();
    } catch {
      // The prompt closes anyway; a sound that will not stop is the shell's to report.
    }
    store.clearIncomingRing();
    toast({ icon: "check", title: "Stopped", text: `${name} knows you found it.`, timeout: 2500 });
  };
  return (
    <Dialog
      open={!!ring}
      className="dialog--ring"
      title={`${name} is looking for this PC`}
      onEscape={() => void stop()}
      illus={
        <span className="ringbell">
          <Icon name="bell" size={40} />
        </span>
      }
      actions={
        <Btn kind="primary" size="lg" onClick={() => void stop()}>
          Stop
        </Btn>
      }
    >
      <p>{api.kind === "mock" ? "In the mock nothing plays; in the app a loud sound plays here until you stop it." : "A loud sound is playing here. Stop it when you’ve found it."}</p>
    </Dialog>
  );
}
