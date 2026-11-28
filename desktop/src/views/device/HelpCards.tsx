/**
 * Help cards for the one step that is missing before a screen can be shown (DESIGN.md 5.6, 7.6), and the
 * other cards that stand beside the device instead of the remote: its screen is in its own window; the screen
 * tools are not downloaded; another Android tool is in the way; this window cannot decode video.
 *
 * Each card says what to do in the device's own words, with a live line where AxiHub really keeps checking
 * (the shell looks at adb every 1.5 s), and the illustration card shows the device's own setting, clearly as
 * an illustration in a card, never drawn inside the device's screen.
 */
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { errorMessage } from "../../api/contract";
import type { Candidate, DeviceScreen, WirelessService } from "../../api/screen";
import { developerOptionsHint, normaliseAddress, normalisePairingCode, toolsProgress } from "../../lib/screen";
import { useHubContext, useScreen } from "../../state/hub";
import type { DeskDevice } from "../../tabletop/deskDevice";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";
import { kindNoun } from "../common";

function Wait({ children }: { children: ReactNode }) {
  return (
    <p className="wait" role="status">
      <span className="spin" aria-hidden="true" />
      {children}
    </p>
  );
}

function More({ summary, children }: { summary: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="more" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{summary}</summary>
      {open ? children : null}
    </details>
  );
}

/** The device's own Developer options row, as an illustration. The switch flips when it really is on. */
export function WirelessIllustration({ d, on }: { d: DeskDevice; on: boolean }) {
  return (
    <figure className="illus">
      <figcaption>
        <Icon name="phone" size={16} />
        On {d.name}
      </figcaption>
      <div className="mock" aria-hidden="true">
        <div className="mh">
          <Icon name="back" size={18} />
          Developer options
        </div>
        <div className="mrow hl">
          <div>
            Wireless debugging<small>Debug mode when Wi-Fi is connected</small>
          </div>
          <span className={`mt${on ? " on" : ""}`} />
        </div>
      </div>
    </figure>
  );
}

export function UsbIllustration({ d }: { d: DeskDevice }) {
  return (
    <figure className="illus">
      <figcaption>
        <Icon name={d.kind === "tablet" ? "screen" : "phone"} size={16} />
        On {d.name}
      </figcaption>
      <div className="mock" aria-hidden="true" style={{ padding: 6 }}>
        <div className="dlg-mock">
          <b>Allow USB debugging?</b>
          <p>The computer’s RSA key fingerprint is shown here.</p>
          <div className="dbtns">
            <span>Cancel</span>
            <span>Allow</span>
          </div>
        </div>
      </div>
    </figure>
  );
}

/** Pairing with the code from "Pair device with pairing code" (a phone that has never used this computer). */
function PairForm({ d }: { d: DeskDevice }) {
  const { screen } = useHubContext();
  const toast = useToast();
  const [services, setServices] = useState<WirelessService[]>([]);
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let stop = false;
    const look = async () => {
      try {
        const found = (await screen.discover()).filter((s) => s.kind === "pairing");
        if (!stop) setServices(found);
      } catch {
        if (!stop) setServices([]);
      }
    };
    void look();
    const t = window.setInterval(() => void look(), 3000);
    return () => {
      stop = true;
      window.clearInterval(t);
    };
  }, [screen]);
  const found = services[0];
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    const target = address.trim() ? normaliseAddress(address) : (found?.address ?? null);
    const digits = normalisePairingCode(code);
    if (!target) return setError("Type the address shown in the pairing dialog, for example 192.0.2.27:40111.");
    if (!digits) return setError("The pairing code is six digits.");
    setBusy(true);
    try {
      const r = await screen.pair(target, digits);
      setCode("");
      toast({ icon: "check", title: `Paired with ${d.name}`, text: r.connected ? "Its screen appears here in a moment." : "AxiHub connects to it by itself in a moment." });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} aria-label={`Pair with ${d.name}`}>
      <p className="note">
        On {d.name}, tap <b>Wireless debugging</b>, then <b>Pair device with pairing code</b>, and type the six digits here.
        {found ? ` Found its pairing dialog at ${found.address}.` : " AxiHub fills in the address when it sees the dialog."}
      </p>
      <div className="form">
        {!found ? <input className="field" value={address} onChange={(e) => setAddress(e.target.value)} placeholder="Address and port" aria-label="Address and port from the pairing dialog" spellCheck={false} /> : null}
        <input className="field" value={code} onChange={(e) => setCode(e.target.value)} placeholder="Six-digit code" aria-label="Pairing code" inputMode="numeric" autoComplete="one-time-code" maxLength={7} />
        <Btn type="submit" kind="primary" size="sm" busy={busy}>
          Pair
        </Btn>
      </div>
      {error ? (
        <p className="note bad" role="alert">
          {error}
        </p>
      ) : null}
    </form>
  );
}

function ConnectByAddress({ d }: { d: DeskDevice }) {
  const { screen } = useHubContext();
  const toast = useToast();
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const target = normaliseAddress(address);
    if (!target) return setError(`Type the address and port under Wireless debugging on ${d.name}, for example 192.0.2.27:37013.`);
    setBusy(true);
    setError(null);
    try {
      await screen.connect(target);
      toast({ icon: "check", title: `Connected to ${d.name}` });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} aria-label={`Connect to ${d.name} by address`}>
      <p className="note">The address and port on {d.name}’s Wireless debugging screen. The port changes each time it is switched on.</p>
      <div className="form">
        <input className="field" value={address} onChange={(e) => setAddress(e.target.value)} placeholder="Address and port" aria-label="Address and port" spellCheck={false} />
        <Btn type="submit" size="sm" busy={busy}>
          Connect
        </Btn>
      </div>
      {error ? (
        <p className="note bad" role="alert">
          {error}
        </p>
      ) : null}
    </form>
  );
}

/** A connected adb device AxiHub cannot tell is this one: the user can say so. */
function Candidates({ d, candidates }: { d: DeskDevice; candidates: Candidate[] }) {
  const { screen } = useHubContext();
  const { busy, run } = useRun();
  const assignable = candidates.filter((c) => c.assignable);
  if (!assignable.length) return null;
  return (
    <div className="pick">
      <p className="note">Something is plugged in, but AxiHub can’t tell which of your devices it is (its AxiHub app may be older). If it is {d.name}, say so and it is remembered.</p>
      {assignable.map((c) => (
        <Btn key={c.serial} size="sm" icon={c.connection === "usb" ? "cable" : "wifi"} busy={busy === c.serial} onClick={() => void run(c.serial, "Couldn’t remember that", () => screen.assign(d.id, c.serial))}>
          {c.label}: this is {d.name}
        </Btn>
      ))}
    </div>
  );
}

function CableTroubles({ d, facts, adbOwn }: { d: DeskDevice; facts: DeviceScreen["facts"]; adbOwn: boolean }) {
  const noun = kindNoun(d.kind);
  return (
    <More summary="Plugged in, but nothing happens?">
      <ol>
        <li>
          <span>
            On {d.name}, turn on Developer options and switch on <b>USB debugging</b>. {developerOptionsHint(d.kind, facts)}
          </span>
        </li>
        <li>
          <span>Try another cable or USB port: some cables only charge. Open the USB notification on the {noun} and choose File transfer.</span>
        </li>
        <li>
          <span>On Windows, if Device Manager lists the {noun} without an “ADB Interface”, install the maker’s USB driver.</span>
        </li>
        {adbOwn ? (
          <li>
            <span>AxiHub uses its own Android connection, and a device on a cable can be used by one tool at a time. Close other Android tools, or share the connection in Settings › Screen view.</span>
          </li>
        ) : null}
      </ol>
    </More>
  );
}

// ---------------------------------------------------------------- the cards

export function WirelessHelp({ d, dev, side, onBasic }: { d: DeskDevice; dev: DeviceScreen | null; side: boolean; onBasic?: () => void }) {
  const { screen, screenStore } = useHubContext();
  const [checking, setChecking] = useState(false);
  const [usb, setUsb] = useState(false);
  const known = !!dev?.facts?.wireless_seen;
  const candidates = dev?.readiness.state === "not_connected" ? dev.readiness.candidates : [];
  const check = async () => {
    setChecking(true);
    try {
      // Look for its connect service on the network, then connect to what is there.
      const found = (await screen.discover().catch(() => [] as WirelessService[])).filter((s) => s.kind === "connect");
      for (const s of found) await screen.connect(s.address).catch(() => {});
      screenStore.apply(await screen.state());
    } finally {
      window.setTimeout(() => setChecking(false), 600);
    }
  };
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <h2>Turn on Wireless debugging to see the screen</h2>
        <p>{known ? `${d.name} switches it off when its Wi-Fi changes. Turn it back on and the screen appears here by itself.` : `${d.name} shows its screen here over Wi-Fi once Wireless debugging is on and this computer is allowed.`}</p>
        <ol>
          <li>
            <span>
              On the {kindNoun(d.kind)}, open <b>Settings › System › Developer options</b>.
            </span>
          </li>
          <li>
            <span>
              Switch on <b>Wireless debugging</b>, and tap <b>Allow</b> if it asks about this network.
            </span>
          </li>
        </ol>
        <Wait>Looking for it every few seconds</Wait>
        <div className="actrow">
          <Btn kind="primary" icon="refresh" busy={checking} onClick={() => void check()}>
            Check now
          </Btn>
          <Btn kind="quiet" aria-expanded={usb} onClick={() => setUsb((u) => !u)}>
            Use a USB cable instead
          </Btn>
          {onBasic ? (
            <Btn kind="quiet" onClick={onBasic}>
              Use basic view for now
            </Btn>
          ) : null}
        </div>
        {usb ? (
          <ol>
            <li>
              <span>
                On {d.name}, switch on <b>USB debugging</b> in Developer options.
              </span>
            </li>
            <li>
              <span>
                Plug it into this PC, unlock it and tap <b>Allow</b> on <b>Allow USB debugging?</b>
              </span>
            </li>
          </ol>
        ) : null}
        <Candidates d={d} candidates={candidates} />
        <More summary={known ? "Still not connecting?" : "First time? Pair with a code"}>
          <PairForm d={d} />
          <div style={{ marginTop: 14 }}>
            <ConnectByAddress d={d} />
          </div>
        </More>
      </div>
      <WirelessIllustration d={d} on={false} />
    </div>
  );
}

export function CableHelp({ d, dev, side, onBasic }: { d: DeskDevice; dev: DeviceScreen | null; side: boolean; onBasic?: () => void }) {
  const adbOwn = useScreen((s) => s.snapshot?.settings.adb_server === "own");
  const harmony = !!dev?.facts?.harmony;
  const candidates = dev?.readiness.state === "not_connected" ? dev.readiness.candidates : [];
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <h2>Plug in a cable to see the screen</h2>
        <p>{harmony ? `${d.name} can show its screen here over USB. Its system has no wireless option.` : `${d.name} can show its screen here over USB.`}</p>
        <ol>
          <li>
            <span>Connect {d.name} to this PC with a USB cable.</span>
          </li>
          <li>
            <span>
              On the {kindNoun(d.kind)}, tap <b>Allow</b> when it asks <b>Allow USB debugging?</b>
            </span>
          </li>
        </ol>
        <Wait>Waiting for the cable</Wait>
        {onBasic ? (
          <div className="actrow">
            <Btn kind="quiet" onClick={onBasic}>
              Use basic view for now
            </Btn>
          </div>
        ) : null}
        <Candidates d={d} candidates={candidates} />
        <CableTroubles d={d} facts={dev?.facts ?? null} adbOwn={adbOwn} />
      </div>
      <UsbIllustration d={d} />
    </div>
  );
}

/** Connected, but the device has not allowed this computer: the USB prompt, or a lost wireless pairing. */
export function AllowHelp({ d, connection, action, side }: { d: DeskDevice; connection: "usb" | "wireless"; action: string; side: boolean }) {
  if (connection === "wireless")
    return (
      <div className={`help${side ? "" : " is-flow"}`}>
        <div className="help-card">
          <h2>Pair {d.name} again to see the screen</h2>
          <p>It no longer recognises this computer for Wireless debugging: the pairing was removed or expired.</p>
          <ol>
            <li>
              <span>
                On {d.name}, open <b>Settings › System › Developer options › Wireless debugging</b>.
              </span>
            </li>
            <li>
              <span>
                Tap <b>Pair device with pairing code</b> and type the code here.
              </span>
            </li>
          </ol>
          <div style={{ marginTop: 12 }}>
            <PairForm d={d} />
          </div>
        </div>
        <WirelessIllustration d={d} on />
      </div>
    );
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <h2>Tap Allow on {d.name}</h2>
        <p>It is plugged in and asking whether to trust this computer.</p>
        <ol>
          <li>
            <span>Unlock {d.name}.</span>
          </li>
          <li>
            <span>
              Tap <b>Allow</b> on <b>Allow USB debugging?</b> Tick “Always allow from this computer” so it does not ask again.
            </span>
          </li>
        </ol>
        <Wait>Waiting for {d.name} to allow it</Wait>
        <More summary={`No prompt on ${d.name}?`}>
          <p className="note">{action}</p>
        </More>
      </div>
      <UsbIllustration d={d} />
    </div>
  );
}

/** The screen tools are not downloaded yet, are downloading, or did not download. */
export function ToolsHelp({ d, side }: { d: DeskDevice; side: boolean }) {
  const { screen } = useHubContext();
  const tools = useScreen((s) => s.snapshot?.tools ?? null);
  const { busy, run } = useRun();
  if (!tools) return null;
  const progress = toolsProgress(tools);
  const fetching = tools.state === "fetching" || tools.state === "checking";
  const failed = tools.state === "failed";
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <span className={`ico${failed ? "" : " ico--plain"}`}>
          <Icon name={failed ? "warn" : "down"} size={22} />
        </span>
        <h2>{failed ? "Couldn’t get the screen tools" : fetching ? "Getting the screen tools" : `See and use ${d.name}’s screen here`}</h2>
        <p>
          {failed
            ? `To show ${d.name}’s screen, AxiHub needs a one-time download of about 11 MB. It stopped: ${tools.message}`
            : "AxiHub needs a one-time download of about 11 MB: the open-source scrcpy tools and Android’s connection tool, checked against a fingerprint built into AxiHub before they are used."}
        </p>
        {fetching ? (
          <div role="status">
            <p className="wait tnum">{progress.text}</p>
            <div className={`meter${progress.fraction === null ? " indet" : ""}`} aria-hidden="true">
              <i style={progress.fraction === null ? undefined : { transform: `scaleX(${progress.fraction})` }} />
            </div>
          </div>
        ) : (
          <div className="actrow">
            <Btn kind="primary" icon={failed ? "refresh" : "down"} busy={busy === "fetch"} onClick={() => void run("fetch", "The download didn’t start", () => screen.fetchTools())}>
              {failed ? "Try again" : "Get the screen tools"}
            </Btn>
          </div>
        )}
      </div>
    </div>
  );
}

/** Another adb (Android Studio, a phone tool) of a different version holds the shared port. */
export function AdbHelp({ side }: { side: boolean }) {
  const { screen, screenStore } = useHubContext();
  const adb = useScreen((s) => s.snapshot?.adb ?? null);
  const { busy, run } = useRun();
  const [confirm, setConfirm] = useState(false);
  const conflict = adb?.state === "conflict";
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <span className="ico">
          <Icon name="warn" size={22} />
        </span>
        <h2>{conflict ? "Another Android tool is in the way" : "AxiHub can’t reach Android devices right now"}</h2>
        <p>
          {conflict
            ? "A different version of Android’s connection tool is already running on this PC, usually started by Android Studio or another phone tool. AxiHub left it alone."
            : `The connection tool did not start${adb?.state === "failed" ? `: ${adb.message}` : ""}. AxiHub tries again every few seconds.`}
        </p>
        {conflict ? (
          <div className="actrow">
            <Btn kind="primary" busy={busy === "own"} onClick={() => void run("own", "Couldn’t change the connection", async () => screenStore.apply(await screen.updateSettings({ adb_server: "own" })))}>
              Use AxiHub’s own
            </Btn>
            <Btn kind="dq" onClick={() => setConfirm(true)}>
              Replace it…
            </Btn>
          </div>
        ) : null}
        {conflict ? <p className="note">Or quit the other tool: AxiHub notices by itself within a few seconds.</p> : null}
      </div>
      <Dialog
        open={confirm}
        title="Replace the other connection?"
        onEscape={() => busy !== "replace" && setConfirm(false)}
        actions={
          <>
            <Btn data-autofocus onClick={() => setConfirm(false)} disabled={busy === "replace"}>
              Cancel
            </Btn>
            <Btn kind="danger" busy={busy === "replace"} onClick={() => void run("replace", "Couldn’t replace it", () => screen.replaceAdbServer()).then((ok) => ok && setConfirm(false))}>
              Replace
            </Btn>
          </>
        }
      >
        <p>The program that started it loses its connection to your devices until it starts its own again. Giving AxiHub its own connection avoids this.</p>
      </Dialog>
    </div>
  );
}

export function ProblemHelp({ d, summary, action, side }: { d: DeskDevice; summary: string; action: string; side: boolean }) {
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <span className="ico">
          <Icon name="warn" size={22} />
        </span>
        <h2>{d.name} isn’t answering</h2>
        <p>{summary}</p>
        <p>{action}</p>
        <Wait>Trying again every few seconds</Wait>
      </div>
    </div>
  );
}

export function UnsupportedHelp({ d, message, side }: { d: DeskDevice; message: string; side: boolean }) {
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <h2>{d.name}’s screen can’t be shown from this PC</h2>
        <p>{message || "Showing a screen needs the screen tools, which are not available for this system."}</p>
      </div>
    </div>
  );
}

/** This web view cannot decode the stream (no WebCodecs): offer the separate viewer instead. */
export function DecodeHelp({ d, message, side, onViewer, viewerBusy }: { d: DeskDevice; message: string; side: boolean; onViewer: () => void; viewerBusy: boolean }) {
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <span className="ico">
          <Icon name="warn" size={22} />
        </span>
        <h2>This window can’t show the screen</h2>
        <p>{message} It can still open in a separate viewer window, where your pointer and keyboard work the same way.</p>
        <div className="actrow">
          <Btn kind="primary" icon="popout" busy={viewerBusy} onClick={onViewer}>
            Open in a separate viewer
          </Btn>
        </div>
        <p className="note">The viewer is scrcpy’s own window, with AxiHub’s icon and {d.name}’s name.</p>
      </div>
    </div>
  );
}

export function PoppedCard({ d, others, side, onForward, onHere, onClose }: { d: DeskDevice; others: string[]; side: boolean; onForward: () => void; onHere: () => void; onClose: () => void }) {
  return (
    <div className={`help${side ? "" : " is-flow"}`}>
      <div className="help-card">
        <h2>Its screen is in its own window</h2>
        <p>
          {d.name}’s screen keeps running there, beside your work{others.length ? `, next to ${others.join(" and ")}` : ""}. It isn’t shown here twice.
        </p>
        <div className="actrow">
          <Btn kind="primary" icon="popout" onClick={onForward}>
            Bring the window forward
          </Btn>
          <Btn icon="screen" onClick={onHere}>
            Show it here instead
          </Btn>
          <Btn kind="quiet" onClick={onClose}>
            Close the window
          </Btn>
        </div>
      </div>
    </div>
  );
}
