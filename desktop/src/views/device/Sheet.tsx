/**
 * The column of paper beside the device (DESIGN.md 7.2): actions and the facts the status line does not say,
 * its notifications, the clipboard, files, and (beyond the design, so nothing is lost) what syncs with it,
 * a connection test and Forget.
 */
import { useMemo, useRef, useState } from "react";
import { errorMessage, PHASE2_CAPABILITIES, type Phase2Capability, type Transfer } from "../../api/contract";
import { useDrop } from "../../app/drop";
import { useNav } from "../../app/nav";
import { useSend } from "../../app/send";
import { describeCapability } from "../../lib/featureAreas";
import { availability, deviceFeatures, unavailableReason } from "../../lib/features";
import { formatClock, formatRtt } from "../../lib/format";
import { autoClipboard, grantText, matchLabel, wirelessStateText } from "../../lib/screen";
import { formatBytes, transferFraction, transferName, transfersWith, webUrl } from "../../lib/transfers";
import type { LiveView } from "../../live/liveStore";
import { useHub, useHubContext, useScreen } from "../../state/hub";
import { clipView, type DeskDevice } from "../../tabletop/deskDevice";
import type { DeskData, ScreenAvail } from "../../tabletop/useDesk";
import { Btn, Switch } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";
import { kindNoun } from "../common";
import { NoteSlip, useFlipList } from "./NoteSlip";

export function screenFact(d: DeskDevice, avail: ScreenAvail, live: LiveView, basic = false, consent = false): string {
  if (live.popped) return "In its own window";
  if (consent) return `Waiting for Allow on the ${kindNoun(d.kind)}`;
  if (live.route === "basic" && live.phase === "on") return "Showing here, basic view (touch only)";
  if (avail.kind === "computer" && !basic) return "Not available for computers yet";
  if (live.phase === "starting") return "Starting";
  if (live.phase === "lost") return "Stopped, trying again";
  if (live.phase === "failed" && live.route !== "basic") return "Stopped";
  if (live.phase === "on") return avail.kind === "ready" && avail.connection === "usb" ? "Showing here, over USB" : "Showing here, over Wi-Fi";
  // Full control is not there, but the device's own AxiHub shares its screen (spec 6.6).
  if (basic && avail.kind !== "ready") return "Basic view now; full control after a setup";
  switch (avail.kind) {
    case "computer":
      return basic ? "Ready" : "Not available for computers yet";
    case "ready":
      return "Ready";
    case "loading":
    case "starting":
      return "Checking";
    case "tools":
      return "Needs the screen tools";
    case "adb":
      return "Another Android tool is in the way";
    case "connect":
      return avail.route === "cable" ? "Needs a USB cable" : "Needs Wireless debugging";
    case "allow":
      return avail.connection === "usb" ? `Waiting for Allow on the ${kindNoun(d.kind)}` : "Needs pairing again";
    case "problem":
      return "Not answering";
    case "unsupported":
      return "Not available on this PC";
  }
}

export function ActionsCard({ d, desk, avail, live, basic, onSendLink }: { d: DeskDevice; desk: DeskData; avail: ScreenAvail; live: LiveView; basic: boolean; onSendLink: () => void }) {
  const session = useHub((s) => s.screenSessions[d.id]);
  const consent = live.route === "basic" && live.phase === "starting" && (session?.state === "requesting" || session?.state === "awaiting_consent");
  const { api } = useHubContext();
  const self = useHub((s) => s.self);
  const toast = useToast();
  const { pickAndSend } = useSend();
  const off = d.state !== "online";
  const ringing = !!desk.ringing[d.id];
  const f = d.paired ? deviceFeatures(self, d.paired) : null;
  const why = (cap: Phase2Capability, what: string) => (off ? `${d.name} is asleep: this needs it awake` : f ? unavailableReason(f[cap], d.name, what) : null);
  const ringWhy = why("ring", "Ringing");
  const sendWhy = why("files", "Sending files");
  const linkWhy = why("link", "Sending links");
  const ring = async () => {
    try {
      if (ringing) await api.stop_ring(d.id);
      else await api.ring(d.id);
    } catch (err) {
      toast({ bad: true, icon: "warn", title: `Couldn’t ring ${d.name}`, text: errorMessage(err), wrap: true });
    }
  };
  return (
    <section className="card" aria-labelledby="c-st">
      <h2 id="c-st" className="vh">
        Actions and details
      </h2>
      <div className="acts3">
        <Btn kind={ringing ? "primary" : undefined} icon="bell" disabled={!!ringWhy} why={ringWhy} onClick={() => void ring()}>
          {ringing ? "Stop" : "Ring"}
        </Btn>
        <Btn icon="upload" disabled={!!sendWhy} why={sendWhy} onClick={() => void pickAndSend(d.id, d.name)}>
          Send file
        </Btn>
        <Btn icon="link" disabled={!!linkWhy} why={linkWhy} onClick={onSendLink}>
          Send link
        </Btn>
      </div>
      {off ? (
        <p className="offnote">
          <Icon name="moon" size={16} />
          <span>Sending and ringing need {d.name} awake. What you see here is this PC’s copy.</span>
        </p>
      ) : null}
      <dl className="facts">
        {d.battery && off ? (
          <>
            <dt>Battery</dt>
            <dd className="tnum">{d.battery.level}% when last seen</dd>
          </>
        ) : null}
        <dt>Screen</dt>
        <dd>{screenFact(d, avail, live, basic, consent)}</dd>
        {d.modelName ? (
          <>
            <dt>Model</dt>
            <dd>{[d.modelName, d.system].filter(Boolean).join(" · ")}</dd>
          </>
        ) : null}
        <ConnectionFacts d={d} />
      </dl>
    </section>
  );
}

/** What the shell knows about an Android device's adb connection, and keeping Wireless debugging on. */
function ConnectionFacts({ d }: { d: DeskDevice }) {
  const { screen } = useHubContext();
  const dev = useScreen((s) => s.snapshot?.devices[d.id] ?? null);
  const { busy, run } = useRun();
  if (!dev || dev.readiness.state !== "ready") return null;
  const w = wirelessStateText(dev.wireless);
  const grant = dev.wireless?.last_grant ? grantText(dev.wireless.last_grant, d.name) : null;
  const canGrant = dev.connection === "wireless" && dev.wireless?.debugging === "enabled" && dev.wireless.granted === false;
  return (
    <>
      <dt>Connected</dt>
      <dd>
        {dev.connection === "usb" ? "By USB cable" : "By Wireless debugging"}
        {dev.match_source === "manual" || dev.match_source === "remembered" ? (
          <>
            {" · "}
            <button className="lnk" type="button" disabled={busy === "forget"} title={matchLabel(dev.match_source, d.name)} onClick={() => void run("forget", "Couldn’t forget it", () => screen.forget(d.id))}>
              Not {d.name}?
            </button>
          </>
        ) : null}
      </dd>
      {w ? (
        <>
          <dt>Wireless debugging</dt>
          <dd>
            {w.text}
            {dev.wireless?.granted ? " · AxiHub keeps it on" : null}
            {canGrant ? (
              <>
                {" · "}
                <button className="lnk" type="button" disabled={busy === "grant"} title="Lets the AxiHub app on it switch Wireless debugging back on when Wi-Fi changes" onClick={() => void run("grant", "Couldn’t give the permission", () => screen.wirelessGrant(d.id))}>
                  Keep it on
                </button>
              </>
            ) : null}
            {grant && grant.tone === "error" ? <span className="cardnote" style={{ display: "block" }}>{grant.text}</span> : null}
          </dd>
        </>
      ) : null}
    </>
  );
}

export function NotificationsCard({ d, desk, replyKey }: { d: DeskDevice; desk: DeskData; replyKey?: string }) {
  const { go } = useNav();
  const self = useHub((s) => s.self);
  const { api } = useHubContext();
  const { busy, run } = useRun();
  const list = desk.unread(d.id);
  const box = useRef<HTMLDivElement>(null);
  const keys = useMemo(() => list.map((n) => n.key), [list]);
  useFlipList(box, keys);
  if (!d.paired) return null;
  const a = availability(self, d.paired, "notifications");
  if (a.state === "no_core" || a.state === "no_peer") return null;
  const noun = kindNoun(d.kind);
  return (
    <section className="card" aria-labelledby="c-n">
      <div className="card-h">
        <h2 id="c-n">Notifications</h2>
        <span className="meta">{list.length ? `${list.length} on the ${noun} now` : ""}</span>
        <button className="lnk" type="button" onClick={() => go({ view: "history", id: d.id })}>
          <Icon name="hist" size={16} />
          History
        </button>
      </div>
      {a.state === "off" ? (
        <div className="empty">
          You switched notifications off for {d.name}.{" "}
          <button className="lnk" type="button" disabled={busy === "on"} onClick={() => void run("on", "Couldn’t switch it on", () => api.set_capability_enabled(d.id, "notifications", true))}>
            Switch them on
          </button>
        </div>
      ) : (
        <div className="notes" ref={box}>
          {list.length ? (
            list.map((n) => (
              <NoteSlip key={n.key} item={n} deviceName={d.name} awake={d.state === "online"} autoReply={n.key === replyKey || (replyKey === "first" && n === list.find((x) => x.actions.some((a) => a.input)))} />
            ))
          ) : (
            <p className="empty">Nothing new on {d.name}.</p>
          )}
        </div>
      )}
    </section>
  );
}

/** The long explanation, shortened for the card when nothing can be done from here right now. */
function shortAuto(text: string, name: string): string {
  if (text.startsWith("Not running.")) return `Starts when ${name} is connected to this PC by cable or Wireless debugging. Until then, copies come here when you share them there.`;
  return text;
}

export function ClipboardCard({ d }: { d: DeskDevice }) {
  const { api, store, screen } = useHubContext();
  const self = useHub((s) => s.self);
  const last = useHub((s) => s.lastClipboard);
  const record = useHub((s) => s.lastCopied[d.id]);
  const snapshot = useScreen((s) => s.snapshot);
  const toast = useToast();
  const { busy, run } = useRun();
  const [copied, setCopied] = useState<string | null>(null);
  if (!d.paired) return null;
  const a = availability(self, d.paired, "clipboard");
  if (a.state === "no_core" || a.state === "no_peer") return null;
  const off = d.state !== "online";
  // The last exchange with this device, either way (get_last_clipboard_for, this run only; spec/phase3.md 7.5).
  // A core without it falls back to the last copy that came from the device.
  const exchanged = record ? clipView(record.content) : null;
  const theirs = exchanged ?? (last && last.origin === d.id ? clipView(last) : null);
  const fromHere = record ? record.direction === "sent" : false;
  const exchangedAt = record?.time ?? theirs?.time ?? 0;
  const mine = last && last.origin === self?.id ? clipView(last) : null;
  const auto = d.paired.platform === "android" ? autoClipboard(d.paired, a, snapshot, snapshot?.settings.worker_autostart ?? false) : null;
  const copyHere = async () => {
    if (!theirs) return;
    try {
      await navigator.clipboard.writeText(theirs.text);
      setCopied("here");
    } catch {
      toast({ bad: true, icon: "warn", title: "Couldn’t copy it here" });
    }
  };
  return (
    <section className="card" aria-labelledby="c-c">
      <div className="card-h">
        <h2 id="c-c">Clipboard</h2>
        <span className="meta">{a.state === "off" ? "Switched off for this device" : "Copies sync by themselves"}</span>
      </div>
      <div className="slips">
        {theirs ? (
          <div className="slip">
            <span className="mt">
              Last copied with {d.name} · {fromHere ? "from this PC" : "from it"}, <span className="tnum">{formatClock(exchangedAt)}</span>
            </span>
            <span className={`v${theirs.kind === "link" ? " link" : ""}`} title={theirs.text}>
              {theirs.short}
            </span>
            {copied === "here" ? (
              <span className="copied">
                <Icon name="check" size={16} />
                Copied
              </span>
            ) : theirs.kind !== "image" && !fromHere ? (
              <button className="btn" type="button" onClick={() => void copyHere()}>
                <Icon name="copy" size={16} />
                Copy here
              </button>
            ) : null}
          </div>
        ) : (
          <div className="slip">
            <span className="mt">Last copied with {d.name}</span>
            <span className="v">Nothing yet since AxiHub started</span>
          </div>
        )}
        <div className="slip">
          <span className="mt">{mine ? <>On this PC’s clipboard · <span className="tnum">{formatClock(mine.time)}</span></> : "On this PC’s clipboard"}</span>
          <span className="v" title={mine?.text}>
            {mine ? mine.short : "Sends what is on this PC’s clipboard now"}
          </span>
          {copied === "sent" ? (
            <span className="copied">
              <Icon name="check" size={16} />
              Sent
            </span>
          ) : (
            <button
              className="btn"
              type="button"
              disabled={off || a.state === "off" || busy === "send"}
              title={off ? `${d.name} is asleep: sending needs it awake` : undefined}
              onClick={() =>
                void run("send", `Couldn’t send to ${d.name}`, async () => {
                  await api.send_clipboard(d.id);
                  await store.refreshLastClipboard().catch(() => {});
                  setCopied("sent");
                })
              }
            >
              <Icon name="send" size={16} />
              Send
            </button>
          )}
        </div>
      </div>
      {auto ? (
        <div className="autoclip">
          <b>Copies from {d.name} arrive by themselves</b>
          <span>{auto.state === "cannot" ? shortAuto(auto.text, d.name) : auto.text}</span>
          {auto.action === "start" ? (
            <Btn size="sm" busy={busy === "worker"} onClick={() => void run("worker", "It didn’t start", () => screen.workerStart(d.id))}>
              Start
            </Btn>
          ) : auto.action === "stop" ? (
            <Btn size="sm" busy={busy === "worker"} onClick={() => void run("worker", "It didn’t stop", () => screen.workerStop(d.id))}>
              Stop
            </Btn>
          ) : auto.state === "busy" ? (
            <span className="spin" aria-hidden="true" />
          ) : null}
        </div>
      ) : null}
    </section>
  );
}

function XferRow({ t }: { t: Transfer }) {
  const p = transferFraction(t);
  const running = t.state === "transferring" || t.state === "offered";
  const status =
    t.state === "transferring"
      ? `${Math.round(p * 100)}%`
      : t.state === "offered"
        ? t.direction === "outgoing"
          ? "Waiting"
          : "Asking you"
        : t.state === "done"
          ? formatClock(t.started_at)
          : t.state === "failed"
            ? t.error
              ? `Stopped: ${t.error}`
              : "Stopped"
            : t.state === "declined"
              ? "Declined"
              : "Cancelled";
  return (
    <div className={`xf${t.state === "failed" ? " failed" : ""}`}>
      <Icon name={t.direction === "incoming" ? "down" : "up"} size={18} />
      <span className="nm" title={transferName(t)}>
        {transferName(t)}
      </span>
      <span className="mt">{status}</span>
      {running ? (
        <span className="bar" role="progressbar" aria-label={transferName(t)} aria-valuenow={Math.round(p * 100)} aria-valuemin={0} aria-valuemax={100}>
          <i style={{ transform: `scaleX(${p})` }} />
        </span>
      ) : null}
    </div>
  );
}

export function FilesCard({ d, desk }: { d: DeskDevice; desk: DeskData }) {
  const { go } = useNav();
  const self = useHub((s) => s.self);
  const transfers = useHub((s) => s.transfers);
  const links = useHub((s) => s.links);
  const drop = useDrop();
  const { shell } = useHubContext();
  const { pickAndSend } = useSend();
  const list = useMemo(() => transfersWith(Object.values(transfers), d.id).slice(0, 3), [transfers, d.id]);
  const myLinks = useMemo(() => links.filter((l) => l.device === d.id).slice(0, 2), [links, d.id]);
  if (!d.paired) return null;
  const a = availability(self, d.paired, "files");
  if (a.state === "no_core" || a.state === "no_peer") return null;
  const verdict = desk.drop(d.id);
  const over = drop.active && drop.over === d.id && verdict.ok;
  const asleep = d.state !== "online";
  return (
    <section className="card" aria-labelledby="c-f">
      <div className="card-h">
        <h2 id="c-f">Files</h2>
        <button className="lnk" type="button" onClick={() => go({ view: "transfers" })}>
          All transfers
        </button>
      </div>
      <button className={`droptray${over ? " is-over" : ""}`} type="button" data-drop={d.id} data-tray disabled={!verdict.ok} title={verdict.ok ? `Choose files to send to ${d.name}` : verdict.message} onClick={() => void pickAndSend(d.id, d.name)}>
        <span className="ico">
          <Icon name={asleep ? "moon" : "down"} size={20} />
        </span>
        <b>{asleep ? "Sending needs it awake" : verdict.ok ? `Drop files on ${d.name}` : "Can’t send files now"}</b>
        <span>{asleep ? "Transfers resume when it wakes" : verdict.ok ? "Here, or on the device itself" : verdict.message}</span>
      </button>
      {list.length ? (
        <div className="xfers">
          {list.map((t) => (
            <XferRow key={t.id} t={t} />
          ))}
        </div>
      ) : null}
      {myLinks.length ? (
        <div className="xfers">
          {myLinks.map((l) => {
            const url = webUrl(l.text);
            return (
              <div className="linkrow" key={l.id}>
                <Icon name="link" size={18} />
                <span className="nm" title={l.text}>
                  {l.direction === "in" ? "Received: " : "Sent: "}
                  {l.text}
                </span>
                {url ? (
                  <button className="lnk" type="button" onClick={() => void shell.openLink(l.text).catch(() => {})}>
                    Open
                  </button>
                ) : (
                  <button className="lnk" type="button" onClick={() => void navigator.clipboard.writeText(l.text).catch(() => {})}>
                    Copy
                  </button>
                )}
              </div>
            );
          })}
        </div>
      ) : null}
    </section>
  );
}

/** What syncs with this device, a connection test, and Forget. */
export function DeviceSettingsCard({ d }: { d: DeskDevice }) {
  const { api, store } = useHubContext();
  const { go } = useNav();
  const self = useHub((s) => s.self);
  const ns = useHub((s) => s.notificationSettings);
  const { busy, run } = useRun();
  const [ping, setPing] = useState<string | null>(null);
  const [forget, setForget] = useState(false);
  const toast = useToast();
  if (!d.paired) return null;
  const p = d.paired;
  const f = deviceFeatures(self, p);
  const caps = PHASE2_CAPABILITIES.filter((c) => f[c].state === "ready" || f[c].state === "off");
  const silent = !!ns?.silent_devices.includes(d.id);
  return (
    <section className="card" aria-labelledby="c-s">
      <div className="card-h">
        <h2 id="c-s">Sync with {d.name}</h2>
      </div>
      {caps.map((c) => {
        const info = describeCapability(c);
        const on = f[c].state === "ready";
        return (
          <div className="tgrow" key={c}>
            <b>{info.title}</b>
            <span>{info.description}</span>
            <Switch on={on} label={info.title} disabled={busy === c} onChange={(v) => void run(c, `Couldn’t change ${info.title.toLowerCase()}`, () => api.set_capability_enabled(d.id, c, v))} />
          </div>
        );
      })}
      {f.notifications.state === "ready" && ns ? (
        <div className="tgrow">
          <b>Pop up its notifications here</b>
          <span>Off: they still arrive and go in the history, quietly.</span>
          <Switch
            on={!silent}
            label="Pop up its notifications here"
            disabled={busy === "silent"}
            onChange={(v) =>
              void run("silent", "Couldn’t change that", async () => {
                const list = v ? ns.silent_devices.filter((x) => x !== d.id) : [...ns.silent_devices, d.id];
                store.setNotificationSettings(await api.update_notification_settings({ silent_devices: list }));
              })
            }
          />
        </div>
      ) : null}
      {f.notifications.state === "ready" && d.paired.platform === "android" ? (
        <div className="tgrow">
          <b>Which apps sync</b>
          <span>Chosen on {d.name} itself.</span>
          <Btn size="sm" onClick={() => go({ view: "appmodes", id: d.id, from: "device" })}>
            See them
          </Btn>
        </div>
      ) : null}
      <div className="actrow">
        <Btn
          size="sm"
          icon="ping"
          busy={busy === "ping"}
          disabled={d.state === "offline" && false}
          onClick={() =>
            void run("ping", `Couldn’t reach ${d.name}`, async () => {
              setPing(null);
              const r = await api.ping(d.id);
              setPing(`Answered in ${formatRtt(r.rtt_ms)}, ${r.path === "direct" ? "directly" : "through the relay"}.`);
            })
          }
        >
          Test the connection
        </Btn>
        <Btn size="sm" kind="dq" onClick={() => setForget(true)}>
          Forget {d.name}…
        </Btn>
      </div>
      {ping ? (
        <p className="cardnote" role="status">
          {ping}
        </p>
      ) : null}
      <Dialog
        open={forget}
        title={`Forget ${d.name}?`}
        onEscape={() => busy !== "forget" && setForget(false)}
        actions={
          <>
            <Btn data-autofocus onClick={() => setForget(false)}>
              Cancel
            </Btn>
            <Btn
              kind="danger"
              busy={busy === "forget"}
              onClick={() =>
                void run("forget", `Couldn’t forget ${d.name}`, async () => {
                  await api.unpair(d.id);
                  setForget(false);
                  toast({ icon: "check", title: `${d.name} was forgotten`, text: "Pair it again any time from Add a device.", timeout: 4000 });
                  go({ view: "home" });
                })
              }
            >
              Forget
            </Btn>
          </>
        }
      >
        <p>
          This PC unpairs from {d.name} and tells it so. They stop syncing straight away; its notification history on this PC is kept until it expires. To use it again, pair it again.
        </p>
      </Dialog>
    </section>
  );
}

export function useTransfersSummary() {
  const transfers = useHub((s) => s.transfers);
  return useMemo(() => Object.values(transfers).filter((t) => t.state === "transferring" || t.state === "offered").length, [transfers]);
}

export { formatBytes };
