import { useEffect, useState } from "react";
import { errorMessage } from "../api/contract";
import type { ClipboardSnapshot, DevEvent } from "../api/shell";
import { formatClock } from "../lib/format";
import { useHubContext, useScreen } from "../state/hub";
import { Button, Switch } from "../ui/primitives";
import { Section } from "../ui/Section";

const MAX_EVENTS = 200;

/**
 * Platform checks (debug builds; Ctrl+Shift+D, or ?view=dev on the dev server). Each button drives
 * one phase 2 platform piece through the same Rust function the core's events will use, with test
 * data in place of a real device, so the pieces can be checked before the core supports phase 2.
 * What the pieces report shows in the event list at the bottom.
 */
export function DevPanel() {
  const { shell } = useHubContext();
  const [available, setAvailable] = useState<boolean | null>(null);
  const [events, setEvents] = useState<DevEvent[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [watching, setWatching] = useState(false);
  const [snapshot, setSnapshot] = useState<ClipboardSnapshot | null>(null);
  const [applyText, setApplyText] = useState("Text from the AxiHub developer panel");
  const [title, setTitle] = useState("Sam Carter");
  const [text, setText] = useState("Are we still on for tonight?");
  const [withReply, setWithReply] = useState(true);
  const [lastKey, setLastKey] = useState<string | null>(null);
  const [ringing, setRinging] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const [lastDrop, setLastDrop] = useState<string[]>([]);
  const [receiveDir, setReceiveDir] = useState<string | null>(null);
  const [link, setLink] = useState("https://example.com/");

  useEffect(() => {
    let cancelled = false;
    void shell.devToolsAvailable().then((ok) => !cancelled && setAvailable(ok));
    void shell.defaultReceiveDir().then((d) => !cancelled && setReceiveDir(d), () => {});
    return () => {
      cancelled = true;
    };
  }, [shell]);

  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void shell
      .onDevEvent((e) => {
        setEvents((list) => [e, ...list].slice(0, MAX_EVENTS));
        if (e.piece === "files") void shell.devLastDrop().then(setLastDrop, () => {});
      })
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [shell]);

  const note = (piece: string, message: string) => setEvents((list) => [{ piece, message, time: Date.now() }, ...list].slice(0, MAX_EVENTS));

  const run = async (id: string, fn: () => Promise<void>) => {
    setBusy(id);
    try {
      await fn();
    } catch (err) {
      note("panel", `${id}: ${errorMessage(err)}`);
    } finally {
      setBusy(null);
    }
  };

  return (
    <article className="page dev-page" aria-labelledby="dev-title">
      <header className="page-head">
        <h1 className="page-head__title" id="dev-title">
          Platform checks
        </h1>
        <p className="page-head__text">
          For development. Each check drives one of this computer&rsquo;s phase 2 pieces with test data, through the code the core will use. The core is not involved, so
          anything that would reach it reports &ldquo;not available yet&rdquo;.
        </p>
      </header>

      {available === false ? (
        <p className="state-note" role="note">
          <strong>Not available here.</strong> These checks run in a debug build of the AxiHub app, not in a browser preview or a release build.
        </p>
      ) : null}

      <Section title="Clipboard">
        <div className="setting">
          <div className="setting__text">
            <span className="setting__title">Listen to the clipboard</span>
            <span className="setting__desc">Copy something in another program: each change is reported below. Content marked private by its source is reported as such and not read.</span>
          </div>
          <div className="setting__control">
            <Switch
              checked={watching}
              disabled={!available || busy === "watch"}
              label="Listen to the clipboard"
              onChange={(on) => run("watch", async () => setWatching(await shell.devClipboardWatch(on)))}
            />
          </div>
        </div>
        <div className="dev-row">
          <Button size="sm" disabled={!available} busy={busy === "read"} onClick={() => run("read", async () => setSnapshot(await shell.devClipboardRead()))} data-dev="clip-read">
            Read the clipboard now
          </Button>
          {snapshot ? (
            <span className="dev-out mono selectable" data-dev="clip-snapshot">
              {snapshot.sensitive ? "private (not read)" : snapshot.own ? "written by AxiHub" : (snapshot.summary ?? snapshot.skipped ?? "nothing to sync")} · seq {snapshot.sequence} · {snapshot.formats.join(", ")}
            </span>
          ) : null}
        </div>
        <div className="dev-row">
          <input className="input dev-input" value={applyText} onChange={(e) => setApplyText(e.target.value)} aria-label="Text to apply" data-dev="clip-text" />
          <Button size="sm" disabled={!available} busy={busy === "apply"} onClick={() => run("apply", () => shell.devClipboardApplyText(applyText))} data-dev="clip-apply">
            Apply as received text
          </Button>
          <Button size="sm" disabled={!available} busy={busy === "image"} onClick={() => run("image", () => shell.devClipboardApplyImage())} data-dev="clip-image">
            Apply a test image
          </Button>
        </div>
      </Section>

      <Section title="Notifications">
        <div className="dev-row">
          <input className="input dev-input" value={title} onChange={(e) => setTitle(e.target.value)} aria-label="Title" data-dev="notify-title" />
          <input className="input dev-input" value={text} onChange={(e) => setText(e.target.value)} aria-label="Text" data-dev="notify-text" />
        </div>
        <div className="dev-row">
          <label className="dev-check">
            <input type="checkbox" checked={withReply} onChange={(e) => setWithReply(e.target.checked)} /> With a reply box
          </label>
          <Button size="sm" disabled={!available} busy={busy === "show"} onClick={() => run("show", async () => setLastKey(await shell.devNotifyShow(title, text, withReply)))} data-dev="notify-show">
            Show a test notification
          </Button>
          <Button size="sm" disabled={!available || !lastKey} busy={busy === "withdraw"} onClick={() => run("withdraw", () => (lastKey ? shell.devNotifyWithdraw(lastKey) : Promise.resolve()))} data-dev="notify-withdraw">
            Withdraw it (dismissed elsewhere)
          </Button>
        </div>
        <p className="footnote">Reply, press a button or dismiss it in the system notification: what came back is listed below.</p>
      </Section>

      <Section title="Files">
        <div className="dev-row">
          <Button size="sm" busy={busy === "pick"} onClick={() => run("pick", async () => setPicked(await shell.pickFiles("Pick files (developer panel)")))} data-dev="files-pick">
            Open the file picker
          </Button>
          <Button
            size="sm"
            disabled={!available || picked.length === 0}
            busy={busy === "reveal"}
            onClick={() => run("reveal", () => shell.revealPath(picked[0] ?? ""))}
            data-dev="files-reveal"
          >
            Show the first in its folder
          </Button>
        </div>
        <dl className="facts">
          <div className="fact">
            <dt className="fact__label">Picked</dt>
            <dd className="fact__value mono selectable dev-paths" data-dev="files-picked">
              {picked.length ? picked.join("\n") : "Nothing yet"}
            </dd>
          </div>
          <div className="fact">
            <dt className="fact__label">Last drop</dt>
            <dd className="fact__value mono selectable dev-paths" data-dev="files-dropped">
              {lastDrop.length ? lastDrop.join("\n") : "Drop files anywhere on this window"}
            </dd>
          </div>
          <div className="fact">
            <dt className="fact__label">Receive folder</dt>
            <dd className="fact__value">
              <span className="mono selectable" data-dev="files-receive">
                {receiveDir ?? "Unknown here"}
              </span>
            </dd>
          </div>
        </dl>
      </Section>

      <Section title="Ring">
        <div className="dev-row">
          <Button size="sm" disabled={!available} busy={busy === "ring"} onClick={() => run("ring", async () => setRinging(await shell.devRing(!ringing)))} data-dev="ring-toggle">
            {ringing ? "Stop the sound" : "Play the ring sound"}
          </Button>
          <span className="dev-out">{ringing ? "Playing in a loop" : "Silent"}</span>
        </div>
      </Section>

      <Section title="Link">
        <div className="dev-row">
          <input className="input dev-input" value={link} onChange={(e) => setLink(e.target.value)} aria-label="Link" data-dev="link-text" />
          <Button size="sm" busy={busy === "link"} onClick={() => run("link", () => shell.openLink(link))} data-dev="link-open">
            Open in the browser
          </Button>
        </div>
      </Section>

      <ScreenChecks available={!!available} note={note} />

      <Section title="What happened" aside={<Button size="sm" variant="ghost" onClick={() => setEvents([])}>Clear</Button>}>
        {events.length === 0 ? (
          <p className="note">Nothing yet.</p>
        ) : (
          <ol className="log dev-log" data-dev="events">
            {events.map((e, i) => (
              <li key={`${e.time}-${i}`} className="log__line">
                <span className="log__time">{formatClock(e.time, true)}</span>
                <span className="log__level">{e.piece}</span>
                <span className="log__msg selectable">{e.message}</span>
              </li>
            ))}
          </ol>
        )}
      </Section>
    </article>
  );
}

/**
 * Android screens on any adb device, paired or not, by its serial (the shell accepts `adb:<serial>`
 * in debug builds only). For trying the feature from a test copy of the app that is not paired with
 * the device. Uses the same Rust functions as the Screen view.
 */
function ScreenChecks({ available, note }: { available: boolean; note: (piece: string, message: string) => void }) {
  const { screen } = useHubContext();
  const snapshot = useScreen((s) => s.snapshot);
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (id: string, fn: () => Promise<unknown>) => {
    setBusy(id);
    try {
      const r = await fn();
      note("screen", `${id}: ${r === undefined ? "done" : JSON.stringify(r)}`);
    } catch (err) {
      note("screen", `${id}: ${errorMessage(err)}`);
    } finally {
      setBusy(null);
    }
  };
  if (!snapshot) return null;
  const tools = snapshot.tools.state === "ready" ? `ready, ${snapshot.tools.version}` : snapshot.tools.state;
  const adb = snapshot.adb.state === "running" ? `port ${snapshot.adb.port}, ${snapshot.adb.started_by_app ? "started by AxiHub" : "already running"}` : snapshot.adb.state;
  return (
    <Section title="Screen (Android)">
      <div className="dev-row">
        <span className="dev-out" data-dev="screen-tools">
          Tools: {tools} · adb: {adb}
        </span>
        {snapshot.tools.state === "missing" || snapshot.tools.state === "failed" ? (
          <Button size="sm" onClick={() => run("fetch", () => screen.fetchTools())} data-dev="screen-fetch">
            Download the tools
          </Button>
        ) : null}
      </div>
      {snapshot.adb_devices.length === 0 ? <p className="note">No adb devices.</p> : null}
      {snapshot.adb_devices.map((d) => {
        const key = `adb:${d.serial}`;
        const session = snapshot.test_sessions[key];
        const other = session?.input_mode === "touch" ? "mouse" : "touch";
        return (
          <div key={d.serial} className="dev-row" data-dev={`screen-device-${d.serial}`}>
            <span className="dev-out mono selectable">
              {d.label} · {d.serial} · {d.connection} · {d.state} · identity {d.identity.status}
              {d.matched ? ` · paired ${d.matched.slice(0, 10)} (${d.match_source})` : ""}
              {session ? ` · session ${session.phase}, ${session.input_mode}${session.window_open ? ", window open" : ""}` : ""}
            </span>
            <Button size="sm" disabled={!available || d.state !== "online" || !!session} busy={busy === `start ${d.serial}`} onClick={() => run(`start ${d.serial}`, () => screen.start(key))} data-dev="screen-start">
              Mirror
            </Button>
            <Button size="sm" disabled={!available || !session} busy={busy === `switch ${d.serial}`} onClick={() => run(`switch ${d.serial}`, () => screen.setInputMode(key, other))} data-dev="screen-switch">
              Switch to {other}
            </Button>
            <Button size="sm" disabled={!available || !session} busy={busy === `stop ${d.serial}`} onClick={() => run(`stop ${d.serial}`, () => screen.stop(key))} data-dev="screen-stop">
              Stop
            </Button>
            <Button size="sm" disabled={!available || d.state !== "online"} busy={busy === `worker ${d.serial}`} onClick={() => run(`worker ${d.serial}`, () => screen.workerCheck(key))} data-dev="screen-worker-check">
              Worker status
            </Button>
            <Button size="sm" disabled={!available || d.state !== "online"} busy={busy === `worker-start ${d.serial}`} onClick={() => run(`worker-start ${d.serial}`, () => screen.workerStart(key))} data-dev="screen-worker-start">
              Start worker
            </Button>
          </div>
        );
      })}
    </Section>
  );
}
