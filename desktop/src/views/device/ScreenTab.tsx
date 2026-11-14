import { AppWindow, Cable, Check, Download, MonitorSmartphone, RotateCw, Square, Wifi } from "lucide-react";
import { useEffect, useId, useState, type FormEvent, type ReactNode } from "react";
import { errorMessage, type PairedDevice } from "../../api/contract";
import type { AdbView, Candidate, ConnKind, DeviceFacts, DeviceScreen, InputMode, Route, ToolsView, WirelessService } from "../../api/screen";
import {
  INPUT_MODES,
  adbProblem,
  candidateLine,
  connectionLabel,
  developerOptionsHint,
  endNote,
  grantText,
  kindWord,
  matchLabel,
  normaliseAddress,
  normalisePairingCode,
  screenPanel,
  sessionLine,
  systemName,
  toolsProgress,
  wirelessKeepApplies,
  wirelessStateText,
} from "../../lib/screen";
import { useHubContext, useScreen } from "../../state/hub";
import { Dialog } from "../../ui/Dialog";
import { Button, ICON_STROKE, Switch } from "../../ui/primitives";
import { Fact, Section } from "../../ui/Section";
import { useToast } from "../../ui/Toasts";

/** Runs a screen command, showing a toast when it fails. Returns whether it worked. */
function useRunner() {
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (key: string, title: string, fn: () => Promise<unknown>): Promise<boolean> => {
    setBusy(key);
    try {
      await fn();
      return true;
    } catch (err) {
      toast({ title, text: errorMessage(err), tone: "error", duration: 9000 });
      return false;
    } finally {
      setBusy(null);
    }
  };
  return { busy, run };
}

/**
 * An Android device's screen, shown in scrcpy's own window. The view walks the user through every
 * state on the way: getting the tools, connecting the device (wireless debugging or a cable, as
 * that device allows), allowing this computer on it, then one button to open the screen, and while
 * it is open the input mode, sound, screen-off and Stop.
 */
export function ScreenTab({ device, onOpenSettings }: { device: PairedDevice; onOpenSettings: () => void }) {
  const snapshot = useScreen((s) => s.snapshot);
  const loadError = useScreen((s) => s.error);
  const dev = snapshot?.devices[device.id] ?? null;
  const panel = screenPanel(snapshot, device.id);

  if (loadError && !snapshot) {
    return (
      <p className="state-note" role="alert">
        <strong>The screen feature did not start.</strong> {loadError}
      </p>
    );
  }

  return (
    <>
      {panel.kind === "loading" || panel.kind === "starting" ? (
        <p className="state-note" role="status">
          <strong>Starting the connection to Android devices…</strong>
        </p>
      ) : null}
      {panel.kind === "unsupported" ? (
        <p className="state-note">
          <strong>Screen mirroring is not available on this computer.</strong> {panel.message || "It needs Windows or Linux on a 64-bit Intel or AMD processor."}
        </p>
      ) : null}
      {panel.kind === "tools" ? <ToolsPanel device={device} tools={panel.tools} /> : null}
      {panel.kind === "adb_problem" ? <AdbProblemPanel adb={panel.adb} /> : null}
      {panel.kind === "connect" ? <ConnectPanel device={device} route={panel.route} candidates={panel.candidates} facts={panel.facts} adbOwn={snapshot?.settings.adb_server === "own"} onOpenSettings={onOpenSettings} /> : null}
      {panel.kind === "unauthorized" ? <UnauthorizedPanel device={device} connection={panel.connection} action={panel.action} /> : null}
      {panel.kind === "problem" ? (
        <p className="state-note" role="status">
          <strong>{panel.summary}</strong> {panel.action}
        </p>
      ) : null}
      {panel.kind === "ready" ? <ReadyPanel device={device} connection={panel.connection} dev={dev} /> : null}
      {panel.kind === "session" ? <SessionPanel device={device} dev={dev} /> : null}

      {dev && (panel.kind === "ready" || panel.kind === "session") ? <MirrorOptions device={device} dev={dev} /> : null}
      {wirelessKeepApplies(dev) && dev ? <KeepWirelessOn device={device} dev={dev} /> : null}
      {dev && dev.serial ? <ConnectionFacts device={device} dev={dev} /> : null}
    </>
  );
}

// ---------------------------------------------------------------- the tools

function ToolsPanel({ device, tools }: { device: PairedDevice; tools: ToolsView }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  const progress = toolsProgress(tools);
  const fetching = tools.state === "fetching" || tools.state === "checking";
  return (
    <section className="screen-lead" aria-labelledby="screen-tools-title">
      <MonitorSmartphone className="screen-lead__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
      <h2 className="screen-lead__title" id="screen-tools-title">
        See and use {device.name}&rsquo;s screen here
      </h2>
      <p className="screen-lead__text">
        AxiHub shows it in a window on this computer, using scrcpy, a free open-source mirroring tool, and Android&rsquo;s own connection tool. They are downloaded once,
        from scrcpy&rsquo;s official release, and checked against a fingerprint built into AxiHub before they are used.
      </p>
      {fetching ? (
        <div className="screen-lead__progress" role="status">
          <p className="screen-lead__status num">{progress.text}</p>
          <span className="meter" aria-hidden="true">
            <span className="meter__fill" style={{ transform: `scaleX(${progress.fraction ?? 0.04})` }} />
          </span>
        </div>
      ) : (
        <>
          {tools.state === "failed" ? (
            <p className="screen-lead__error" role="alert">
              <strong>The download did not finish.</strong> {tools.message}
            </p>
          ) : null}
          <div className="row-actions">
            <Button
              variant="primary"
              size="lg"
              icon={tools.state === "failed" ? <RotateCw strokeWidth={ICON_STROKE} aria-hidden="true" /> : <Download strokeWidth={ICON_STROKE} aria-hidden="true" />}
              busy={busy === "fetch"}
              onClick={() => run("fetch", "Could not start the download", () => screen.fetchTools())}
            >
              {tools.state === "failed" ? "Try again" : "Download the screen tools"}
            </Button>
            <span className="row-actions__note">About 11 MB, once. They stay on this computer for all your Android devices.</span>
          </div>
        </>
      )}
    </section>
  );
}

// ---------------------------------------------------------------- adb in the way

function AdbProblemPanel({ adb }: { adb: AdbView }) {
  const { screen, screenStore } = useHubContext();
  const { busy, run } = useRunner();
  const [confirm, setConfirm] = useState(false);
  const p = adbProblem(adb);
  return (
    <>
      <p className="state-note" role="alert">
        <strong>{p.title}.</strong> {p.text}
      </p>
      {adb.state === "conflict" ? (
        <Section title="What you can do">
          <div className="setting">
            <div className="setting__text">
              <span className="setting__title">Give AxiHub its own connection</span>
              <span className="setting__desc">
                AxiHub then runs its own copy on a separate port and leaves the other tool alone. A device plugged in by cable can be used by only one of them at a time.
              </span>
            </div>
            <div className="setting__control">
              <Button
                variant="primary"
                busy={busy === "own"}
                onClick={() => run("own", "Could not change the connection", async () => screenStore.apply(await screen.updateSettings({ adb_server: "own" })))}
              >
                Use its own
              </Button>
            </div>
          </div>
          <div className="setting">
            <div className="setting__text">
              <span className="setting__title">Close the other tool</span>
              <span className="setting__desc">Quit Android Studio or the other phone program. AxiHub notices by itself within a few seconds.</span>
            </div>
          </div>
          <div className="setting">
            <div className="setting__text">
              <span className="setting__title">Replace it</span>
              <span className="setting__desc">Stops the other tool&rsquo;s connection and starts AxiHub&rsquo;s. Programs that were using it lose their devices until they start it again.</span>
            </div>
            <div className="setting__control">
              <Button variant="danger-quiet" onClick={() => setConfirm(true)}>
                Replace…
              </Button>
            </div>
          </div>
        </Section>
      ) : null}
      <Dialog open={confirm} onCancel={() => busy !== "replace" && setConfirm(false)} labelledBy="adb-replace-title" describedBy="adb-replace-text" initialFocus="[data-autofocus]">
        <div className="dialog__body">
          <h2 className="dialog__title" id="adb-replace-title">
            Replace the other connection?
          </h2>
          <p className="dialog__text" id="adb-replace-text">
            The program that started it (for example Android Studio) loses its connection to your devices until it starts its own again, which may replace AxiHub&rsquo;s in
            turn. Giving AxiHub its own connection avoids this.
          </p>
        </div>
        <div className="dialog__actions">
          <Button data-autofocus onClick={() => setConfirm(false)} disabled={busy === "replace"}>
            Cancel
          </Button>
          <Button
            variant="danger"
            busy={busy === "replace"}
            onClick={async () => {
              if (await run("replace", "Could not replace it", () => screen.replaceAdbServer())) setConfirm(false);
            }}
          >
            Replace
          </Button>
        </div>
      </Dialog>
    </>
  );
}

// ---------------------------------------------------------------- not connected

function routeSentence(device: PairedDevice, route: Route, facts: DeviceFacts | null): string {
  if (route === "wireless") return `It can be connected over Wi-Fi with wireless debugging, or with a USB cable.`;
  if (route === "cable") {
    return facts?.harmony
      ? `${device.name} runs HarmonyOS, which has no wireless debugging, so it connects with a USB cable.`
      : `${device.name} connects with a USB cable (wireless debugging needs Android 11 or newer).`;
  }
  return "Connect it with a USB cable, or over Wi-Fi with wireless debugging (Android 11 or newer).";
}

function ConnectPanel({
  device,
  route,
  candidates,
  facts,
  adbOwn,
  onOpenSettings,
}: {
  device: PairedDevice;
  route: Route;
  candidates: Candidate[];
  facts: DeviceFacts | null;
  adbOwn: boolean;
  onOpenSettings: () => void;
}) {
  return (
    <>
      <p className="state-note" role="status">
        <strong>{device.name} is not connected to this computer.</strong> {routeSentence(device, route, facts)}
      </p>
      {candidates.length > 0 ? <Candidates device={device} candidates={candidates} /> : null}
      {route !== "cable" ? <WirelessSetup device={device} facts={facts} /> : null}
      {route !== "wireless" ? <CableSetup device={device} facts={facts} adbOwn={adbOwn} onOpenSettings={onOpenSettings} /> : null}
      {route === "wireless" ? (
        <Disclosure summary="Use a USB cable instead">
          <CableSteps device={device} facts={facts} />
        </Disclosure>
      ) : null}
    </>
  );
}

function Candidates({ device, candidates }: { device: PairedDevice; candidates: Candidate[] }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  return (
    <Section title="Connected to this computer">
      <ul className="cand-list">
        {candidates.map((c) => (
          <li key={c.serial} className="cand">
            {c.connection === "usb" ? <Cable className="cand__icon" strokeWidth={ICON_STROKE} aria-hidden="true" /> : <Wifi className="cand__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />}
            <div className="cand__text">
              <span className="cand__title">{candidateLine(c)}</span>
              <span className="cand__desc">
                {c.assignable
                  ? `AxiHub cannot tell which of your devices this is (its AxiHub app may be an older version). If it is ${device.name}, say so and it is remembered.`
                  : (c.action ?? c.summary ?? "")}
              </span>
            </div>
            {c.assignable ? (
              <Button size="sm" busy={busy === c.serial} onClick={() => run(c.serial, "Could not remember that", () => screen.assign(device.id, c.serial))}>
                This is {device.name}
              </Button>
            ) : null}
          </li>
        ))}
      </ul>
    </Section>
  );
}

/** A help disclosure whose content is mounted only while it is open (the pairing form inside one
 * looks for devices on the network, which should not happen while nobody is looking). */
function Disclosure({ summary, children }: { summary: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="disclosure" open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>{summary}</summary>
      {open ? children : null}
    </details>
  );
}

function Steps({ children }: { children: ReactNode }) {
  return <ol className="steps-list">{children}</ol>;
}

function WirelessSetup({ device, facts }: { device: PairedDevice; facts: DeviceFacts | null }) {
  const known = !!facts?.wireless_seen;
  const kind = kindWord(device.device_type);
  return (
    <Section title={known ? "Reconnect over Wi-Fi" : "Connect over Wi-Fi"}>
      {known ? (
        <>
          <Steps>
            <li>
              On {device.name}, open Settings &gt; Developer options &gt; <b>Wireless debugging</b> and switch it on. Android switches it off whenever Wi-Fi drops or
              changes.
            </li>
            <li>Keep {device.name} on the same Wi-Fi as this computer. AxiHub connects by itself within a few seconds.</li>
          </Steps>
          <Disclosure summary="Still not connecting?">
            <ConnectByAddress device={device} />
            <p className="disclosure__lead">If the {kind} forgot this computer, pair it again:</p>
            <PairForm device={device} />
          </Disclosure>
        </>
      ) : (
        <>
          <Steps>
            <li>
              On {device.name}, turn on Developer options. {developerOptionsHint(device.device_type, facts)}
            </li>
            <li>
              In Developer options, switch on <b>Wireless debugging</b> and allow it on this network.
            </li>
            <li>
              Tap <b>Wireless debugging</b>, then <b>Pair device with pairing code</b>. Keep that dialog open.
            </li>
            <li>Enter the six-digit code it shows here.</li>
          </Steps>
          <PairForm device={device} />
        </>
      )}
    </Section>
  );
}

/** Pairing with the code from the device's "Pair device with pairing code" dialog. */
function PairForm({ device }: { device: PairedDevice }) {
  const { screen } = useHubContext();
  const toast = useToast();
  const id = useId();
  const [services, setServices] = useState<WirelessService[]>([]);
  const [address, setAddress] = useState("");
  const [typed, setTyped] = useState(false);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Looks for pairing dialogs on the network every few seconds while the form is on screen.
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
    const t = setInterval(() => void look(), 3000);
    return () => {
      stop = true;
      clearInterval(t);
    };
  }, [screen]);

  const found = services[0];
  const target = typed || !found ? normaliseAddress(address) : found.address;
  const digits = normalisePairingCode(code);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!target) {
      setError("Type the IP address and port shown in the pairing dialog, for example 10.0.0.27:40111.");
      return;
    }
    if (!digits) {
      setError("The pairing code is six digits.");
      return;
    }
    setBusy(true);
    try {
      const r = await screen.pair(target, digits);
      setCode("");
      toast({ title: `Paired with ${device.name}`, text: r.connected ? "Connected. Its screen is ready to open." : "AxiHub connects to it by itself in a moment." });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="pair-form" onSubmit={submit} aria-label={`Pair with ${device.name}`}>
      {found && !typed ? (
        <p className="pair-form__found" role="status">
          <Check className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
          <span>
            Found a pairing dialog at <span className="num">{found.address}</span>.
          </span>
          <button type="button" className="link-button" onClick={() => setTyped(true)}>
            Type the address instead
          </button>
        </p>
      ) : (
        <div className="pair-form__field">
          <label className="field__label" htmlFor={`${id}-addr`}>
            IP address and port
          </label>
          <p className="field__hint" id={`${id}-addr-hint`}>
            Shown in the pairing dialog, for example 10.0.0.27:40111.{found ? null : " AxiHub fills it in by itself when it can see the dialog on the network."}
          </p>
          <input
            id={`${id}-addr`}
            className="input pair-form__addr num"
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            autoComplete="off"
            spellCheck={false}
            inputMode="url"
            aria-describedby={`${id}-addr-hint`}
          />
        </div>
      )}
      <div className="pair-form__field">
        <label className="field__label" htmlFor={`${id}-code`}>
          Pairing code
        </label>
        <div className="pair-form__row">
          <input
            id={`${id}-code`}
            className="input pair-form__code num"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            autoComplete="one-time-code"
            inputMode="numeric"
            maxLength={7}
            placeholder="000000"
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? `${id}-err` : undefined}
          />
          <Button type="submit" variant="primary" busy={busy}>
            Pair
          </Button>
        </div>
      </div>
      {error ? (
        <p className="field__error" id={`${id}-err`} role="alert">
          {error}
        </p>
      ) : null}
    </form>
  );
}

function ConnectByAddress({ device }: { device: PairedDevice }) {
  const { screen } = useHubContext();
  const toast = useToast();
  const id = useId();
  const [address, setAddress] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const target = normaliseAddress(address);
    if (!target) {
      setError("Type the IP address and port shown under Wireless debugging, for example 10.0.0.27:37013.");
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await screen.connect(target);
      toast({ title: `Connected to ${device.name}` });
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form className="pair-form" onSubmit={submit} aria-label={`Connect to ${device.name} by address`}>
      <div className="pair-form__field">
        <label className="field__label" htmlFor={`${id}-addr`}>
          Connect by address
        </label>
        <p className="field__hint" id={`${id}-hint`}>
          The IP address and port on {device.name}&rsquo;s Wireless debugging screen. The port changes each time wireless debugging is switched on.
        </p>
        <div className="pair-form__row">
          <input
            id={`${id}-addr`}
            className="input pair-form__addr num"
            value={address}
            onChange={(e) => setAddress(e.target.value)}
            autoComplete="off"
            spellCheck={false}
            aria-describedby={error ? `${id}-hint ${id}-err` : `${id}-hint`}
            aria-invalid={error ? true : undefined}
          />
          <Button type="submit" busy={busy}>
            Connect
          </Button>
        </div>
      </div>
      {error ? (
        <p className="field__error" id={`${id}-err`} role="alert">
          {error}
        </p>
      ) : null}
    </form>
  );
}

function CableSteps({ device, facts }: { device: PairedDevice; facts: DeviceFacts | null }) {
  return (
    <Steps>
      <li>
        On {device.name}, turn on Developer options. {developerOptionsHint(device.device_type, facts)}
      </li>
      <li>
        In Developer options, switch on <b>USB debugging</b>.
      </li>
      <li>Plug {device.name} into this computer with a USB cable, and unlock it.</li>
      <li>
        Tap <b>Allow</b> on &ldquo;Allow USB debugging?&rdquo;, and tick &ldquo;Always allow from this computer&rdquo; so it does not ask again.
      </li>
    </Steps>
  );
}

function CableSetup({ device, facts, adbOwn, onOpenSettings }: { device: PairedDevice; facts: DeviceFacts | null; adbOwn: boolean; onOpenSettings: () => void }) {
  return (
    <Section title="Connect with a USB cable">
      <CableSteps device={device} facts={facts} />
      <Disclosure summary="Plugged in, but nothing shows up?">
        <ul className="hint-list">
          <li>Try another cable or USB port. Some cables only charge.</li>
          <li>
            On {device.name}, open the USB notification and choose <b>File transfer</b>; some {systemName(facts)} devices offer debugging only in that mode.
          </li>
          <li>Switch USB debugging off and on again, then unplug and replug the cable.</li>
          <li>
            On Windows, open Device Manager. If the {kindWord(device.device_type)} is listed without an &ldquo;ADB Interface&rdquo; (for example as a generic &ldquo;WinUsb
            Device&rdquo;), Windows has no Android driver for it: install the maker&rsquo;s USB driver, or use wireless debugging if the {kindWord(device.device_type)} has it.
          </li>
          {adbOwn ? (
            <li>
              AxiHub uses its own connection, and a device on a cable can be held by only one Android tool at a time. Close other Android tools, or{" "}
              <button type="button" className="link-button" onClick={onOpenSettings}>
                share the connection in Settings
              </button>
              .
            </li>
          ) : null}
        </ul>
      </Disclosure>
    </Section>
  );
}

// ---------------------------------------------------------------- not allowed yet

function UnauthorizedPanel({ device, connection, action }: { device: PairedDevice; connection: ConnKind; action: string }) {
  return (
    <>
      <p className="state-note" role="status">
        <strong>{device.name} has not allowed this computer yet.</strong>{" "}
        {connection === "usb"
          ? `Unlock it and tap Allow on “Allow USB debugging?”. Tick “Always allow from this computer” so it does not ask again.`
          : `It no longer recognises this computer for wireless debugging (the pairing was removed or expired). Pair it again below.`}
      </p>
      {connection === "usb" ? (
        <Disclosure summary={`No prompt on ${device.name}?`}>
          <p className="disclosure__text">{action}</p>
        </Disclosure>
      ) : (
        <Section title="Pair again">
          <Steps>
            <li>
              On {device.name}, open Settings &gt; Developer options &gt; <b>Wireless debugging</b>.
            </li>
            <li>
              Tap <b>Pair device with pairing code</b> and enter the code here.
            </li>
          </Steps>
          <PairForm device={device} />
        </Section>
      )}
    </>
  );
}

// ---------------------------------------------------------------- ready, and open

function ReadyPanel({ device, connection, dev }: { device: PairedDevice; connection: ConnKind; dev: DeviceScreen | null }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  const note = endNote(dev?.last_end ?? null, device.name);
  return (
    <section className="screen-lead" aria-labelledby="screen-ready-title">
      <MonitorSmartphone className="screen-lead__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
      <h2 className="screen-lead__title" id="screen-ready-title">
        {device.name}&rsquo;s screen
      </h2>
      <p className="screen-lead__text">
        Opens in its own window on this computer, connected by {connection === "usb" ? "USB cable" : "wireless debugging"}. Use it with the mouse and keyboard; sound plays
        here.
      </p>
      {note ? (
        <p className="screen-lead__note" data-tone={note.tone} role="status">
          <strong>{note.title}</strong> {note.text}
        </p>
      ) : null}
      <div className="row-actions">
        <Button
          variant="primary"
          size="lg"
          icon={<MonitorSmartphone strokeWidth={ICON_STROKE} aria-hidden="true" />}
          busy={busy === "start"}
          onClick={() => run("start", `Could not open ${device.name}’s screen`, () => screen.start(device.id))}
        >
          {note?.tone === "info" ? "Open again" : "Open screen"}
        </Button>
      </div>
    </section>
  );
}

function SessionPanel({ device, dev }: { device: PairedDevice; dev: DeviceScreen | null }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  const s = dev?.session;
  if (!s) return null;
  const warnings = s.issues.filter((i) => i.severity === "warning");
  const errors = s.issues.filter((i) => i.severity === "error");
  return (
    <section className="screen-lead" aria-labelledby="screen-open-title">
      <AppWindow className="screen-lead__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
      <h2 className="screen-lead__title" id="screen-open-title">
        {device.name}&rsquo;s screen is open
      </h2>
      <p className="screen-lead__text" role="status">
        {sessionLine(s)}
      </p>
      {[...errors, ...warnings].map((i) => (
        <p key={i.message} className="screen-lead__note" data-tone={i.severity === "error" ? "error" : "info"}>
          {i.message} {i.hint ?? ""}
        </p>
      ))}
      <div className="row-actions">
        <Button
          icon={<AppWindow strokeWidth={ICON_STROKE} aria-hidden="true" />}
          disabled={!s.window_open}
          busy={busy === "show"}
          onClick={() => run("show", "Could not bring the window forward", () => screen.showWindow(device.id))}
        >
          Show window
        </Button>
        <Button
          icon={<Square strokeWidth={ICON_STROKE} aria-hidden="true" />}
          busy={busy === "stop" || s.phase === "stopping"}
          onClick={() => run("stop", "Could not stop it", () => screen.stop(device.id))}
        >
          Stop
        </Button>
      </div>
    </section>
  );
}

/** Input mode, sound and screen-off: for the next session, or applied to the open one. */
function MirrorOptions({ device, dev }: { device: PairedDevice; dev: DeviceScreen }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  const toast = useToast();
  const s = dev.session && dev.session.phase !== "ended" ? dev.session : null;
  const mode: InputMode = s?.switching_to ?? s?.input_mode ?? dev.prefs.input_mode;
  const audio = s?.audio ?? dev.prefs.audio;
  const screenOff = s?.turn_screen_off ?? dev.prefs.turn_screen_off;
  const changing = !!s && (s.restarting || !!s.switching_to);
  const groupId = useId();

  const choose = (m: InputMode) => {
    if (m === mode) return;
    void run("mode", "Could not switch the input mode", async () => {
      const report = await screen.setInputMode(device.id, m);
      if (report) toast({ title: `${m === "touch" ? "Touch" : "Mouse"} mode`, text: `Switched in ${(report.total_ms / 1000).toFixed(1)} s.` });
    });
  };

  return (
    <>
      <Section title="Input">
        <div className="choices" role="radiogroup" aria-labelledby={`${groupId}-label`}>
          <span className="visually-hidden" id={`${groupId}-label`}>
            How the mouse and keyboard reach {device.name}
          </span>
          {INPUT_MODES.map((m) => (
            <button
              key={m.mode}
              type="button"
              role="radio"
              className="choice"
              aria-checked={m.mode === mode}
              tabIndex={m.mode === mode ? 0 : -1}
              disabled={changing || busy === "mode"}
              onClick={() => choose(m.mode)}
              onKeyDown={(e) => {
                if (["ArrowDown", "ArrowUp", "ArrowLeft", "ArrowRight"].includes(e.key)) {
                  e.preventDefault();
                  choose(m.mode === "touch" ? "mouse" : "touch");
                }
              }}
            >
              <span className="choice__dot" aria-hidden="true" />
              <span className="choice__text">
                <span className="choice__title">
                  {m.title}
                  {s?.switching_to === m.mode ? <span className="choice__busy"> · switching…</span> : null}
                </span>
                <span className="choice__desc">{m.text}</span>
              </span>
            </button>
          ))}
        </div>
        <p className="footnote">
          {s ? "Switching reopens the window in the same place, in about a second." : "Used when the screen opens; you can switch while it is open."}
          {mode === "mouse" ? " In mouse mode the window keeps the pointer while it has the focus; press the left Alt key to get it back." : ""}
        </p>
      </Section>
      <Section title="While it is open">
        <div className="setting">
          <div className="setting__text">
            <span className="setting__title">Sound on this computer</span>
            <span className="setting__desc" id={`${groupId}-audio`}>
              {device.name}&rsquo;s sound plays here instead of on the {kindWord(device.device_type)}. Needs Android 11 or newer.
            </span>
          </div>
          <div className="setting__control">
            <Switch
              checked={audio}
              disabled={changing || busy === "audio"}
              label="Sound on this computer"
              describedBy={`${groupId}-audio`}
              onChange={(v) => void run("audio", "Could not change the sound", () => screen.setOptions(device.id, { audio: v }))}
            />
          </div>
        </div>
        <div className="setting">
          <div className="setting__text">
            <span className="setting__title">Turn {device.name}&rsquo;s screen off</span>
            <span className="setting__desc" id={`${groupId}-off`}>
              Its own screen stays dark while you use it from here; it comes back on when you stop.
            </span>
          </div>
          <div className="setting__control">
            <Switch
              checked={screenOff}
              disabled={changing || busy === "off"}
              label={`Turn ${device.name}'s screen off`}
              describedBy={`${groupId}-off`}
              onChange={(v) => void run("off", "Could not change that", () => screen.setOptions(device.id, { turn_screen_off: v }))}
            />
          </div>
        </div>
        {s ? <p className="footnote">Changing these reopens the window, in the same place, within about a second.</p> : null}
      </Section>
    </>
  );
}

// ---------------------------------------------------------------- keeping wireless debugging on

function KeepWirelessOn({ device, dev }: { device: PairedDevice; dev: DeviceScreen }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  const w = dev.wireless;
  const result = w?.last_grant ? grantText(w.last_grant, device.name) : null;
  return (
    <Section title="Keep wireless debugging on">
      <p className="note">
        Android switches wireless debugging off whenever Wi-Fi drops, and {device.name} cannot be reached until someone switches it on again. The AxiHub app on {device.name}{" "}
        can switch it back on by itself, once this computer gives it permission.
      </p>
      {w?.granted ? (
        <p className="ok-line" role="status">
          <Check className="inline-icon" strokeWidth={ICON_STROKE} aria-hidden="true" /> Set up. The AxiHub app on {device.name} can switch wireless debugging back on.
        </p>
      ) : (
        <>
          {result && result.tone === "error" ? (
            <p className="state-note state-note--error" role="alert">
              <strong>{device.name} refused.</strong> {result.text}
            </p>
          ) : null}
          <div className="row-actions">
            <Button busy={busy === "grant"} onClick={() => run("grant", "Could not give the permission", () => screen.wirelessGrant(device.id))}>
              {result ? "Try again" : "Give permission"}
            </Button>
            <span className="row-actions__note">Changes one permission of the AxiHub app on {device.name}; nothing else.</span>
          </div>
        </>
      )}
    </Section>
  );
}

// ---------------------------------------------------------------- the connection

function ConnectionFacts({ device, dev }: { device: PairedDevice; dev: DeviceScreen }) {
  const { screen } = useHubContext();
  const { busy, run } = useRunner();
  const f = dev.facts;
  const system = f?.android_version ? (f.harmony ? `HarmonyOS (Android ${f.android_version})` : `Android ${f.android_version}`) : null;
  const wirelessText = wirelessStateText(dev.wireless);
  return (
    <Section title="Connection">
      <dl className="facts">
        <Fact label="Connected by">{connectionLabel(dev.connection)}</Fact>
        <Fact
          label="Recognised"
          detail={
            dev.match_source === "manual" || dev.match_source === "remembered" ? (
              <button type="button" className="link-button" disabled={busy === "forget"} onClick={() => run("forget", "Could not forget it", () => screen.forget(device.id))}>
                Not {device.name}? Forget it
              </button>
            ) : undefined
          }
        >
          {matchLabel(dev.match_source, device.name) || <span className="muted">Not yet</span>}
        </Fact>
        {dev.label ? <Fact label="Model">{dev.label}</Fact> : null}
        {system ? <Fact label="System">{system}</Fact> : null}
        {wirelessText ? (
          <Fact label="Wireless debugging" detail={wirelessText.detail ? <span className="muted">{wirelessText.detail}</span> : undefined}>
            {wirelessText.text}
          </Fact>
        ) : null}
      </dl>
    </Section>
  );
}
