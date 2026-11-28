/**
 * A device (DESIGN.md 7.2 and section 5, spec/phase3.md 1): the device stays in your hand; its papers lie
 * beside it.
 *
 * - **Overview**: a stage with the device large and, beside it, its live screen's remote, the invitation to
 *   show its screen, the two routes (basic view now, full control after a setup) or the help card for the
 *   one missing step; a column of paper with its actions, notifications, the new cards (unread messages,
 *   missed calls, what plays), clipboard and files.
 * - **Messages, Calls, Files**: the head folds into one line, the device steps back into a rail (with its
 *   live screen still running, the phone's keys under it, and what plays), and the paper takes the width.
 *   Switching papers is not leaving the page: the device flies to its new place and the session goes on.
 *
 * Full control starts by itself when the page opens (after the pick-up flight settles); basic view is asked
 * for on the device each time, so only "Show it now" starts it. Leaving the page stops either, unless the
 * screen has been popped out into its own window.
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type FormEvent } from "react";
import { errorMessage } from "../../api/contract";
import { useDrop } from "../../app/drop";
import { useFx } from "../../app/fx";
import { flightOf, useNav } from "../../app/nav";
import { availability } from "../../lib/features";
import { currentPaper, missedSince, papersFor, PAPER_LABELS, type PaperId } from "../../lib/papers";
import { useNow } from "../../lib/useNow";
import type { Route } from "../../app/route";
import { useLive, useLiveStore, useLiveViews } from "../../live/context";
import type { LiveRoute, LiveView } from "../../live/liveStore";
import { reducedMotion, springEl } from "../../motion/spring";
import { useHub, useHubContext, useScreen } from "../../state/hub";
import { SELF_ID, sinceWords, type DeskDevice } from "../../tabletop/deskDevice";
import { formatClock } from "../../lib/format";
import { Device } from "../../tabletop/Device";
import { Face, type FaceCtx } from "../../tabletop/Face";
import { measure } from "../../tabletop/models";
import { useHop, useRing } from "../../tabletop/motion";
import { adbDeskDevice, useDesk, type DeskData, type ScreenAvail } from "../../tabletop/useDesk";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { kindNoun } from "../common";
import { ThisPcPage } from "../thispc/ThisPc";
import { basicEndOf, BasicEndedCard, ConsentCards, RoutesCard, ShowMeHowDialog } from "./BasicScreen";
import { AdbHelp, AllowHelp, CableHelp, DecodeHelp, PoppedCard, ProblemHelp, ToolsHelp, UnsupportedHelp, WirelessHelp } from "./HelpCards";
import { CallsCard } from "./overview/CallsCard";
import { MessagesCard } from "./overview/MessagesCard";
import { PlayingCard, RailMini } from "./overview/PlayingCard";
import { CallsPaper } from "./papers/CallsPaper";
import { FilesPaper } from "./papers/FilesPaper";
import { MessagesPaper } from "./papers/MessagesPaper";
import { Remote } from "./Remote";
import { ActionsCard, ClipboardCard, DeviceSettingsCard, FilesCard, NotificationsCard } from "./Sheet";

export function useWindowWidth(): number {
  const [w, setW] = useState(() => window.innerWidth);
  useEffect(() => {
    const on = () => setW(window.innerWidth);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return w;
}

/** The paper each device had open last (this run): opening a device again opens it there. */
const lastPaper = new Map<string, PaperId>();

/** Where the device stood before a paper switch, for its flight to the new place. */
let flipFrom: DOMRect | null = null;

/** Opens a paper of the device whose page shows, from the switcher or a card: the device will fly. */
export function openPaper(go: (r: Route) => void, id: string, paper: PaperId, extra: Partial<Extract<Route, { view: "device" }>> = {}): void {
  flipFrom = document.querySelector(".pagehost .stage-obj .dv")?.getBoundingClientRect() ?? null;
  go({ view: "device", id, paper, ...extra });
}

export function rememberedPaper(id: string): PaperId | undefined {
  return lastPaper.get(id);
}

interface DevicePageProps {
  id: string;
  reply?: string;
  kind?: "phone" | "tablet";
  paper?: PaperId;
  thread?: string;
  compose?: boolean;
}

export function DevicePage({ id, reply, kind, paper, thread, compose }: DevicePageProps) {
  const desk = useDesk();
  const adb = useScreen((s) => (id.startsWith("adb:") ? s.snapshot?.adb_devices.find((a) => `adb:${a.serial}` === id) : undefined));
  if (id === SELF_ID) return <ThisPcPage />;
  const d = id.startsWith("adb:") ? adbDeskDevice(id, adb, kind ?? "phone") : desk.byId[id];
  if (!d) return null;
  return <DeviceView d={d} desk={desk} reply={reply} paper={paper} thread={thread} compose={compose} />;
}

/** What stands beside the device on the stage. */
type Beside =
  | { kind: "none" }
  | { kind: "remote" }
  | { kind: "invite" }
  | { kind: "routes" }
  | { kind: "consent" }
  | { kind: "ended"; end: "declined" | "no_answer" | "busy" }
  | { kind: "popped" }
  | { kind: "decode"; message: string }
  | { kind: "help"; avail: ScreenAvail };

/** Whether basic view can be asked for: the device's own AxiHub shares its screen, and it is awake. */
export interface BasicState {
  /** "Show it now" is possible. */
  can: boolean;
  /** The user chose "Set up full control": the help for the missing step shows instead of the routes. */
  setup: boolean;
}

function besideOf(avail: ScreenAvail, lv: LiveView, pending: boolean, basic: BasicState, sessionState: string | null, end: ReturnType<typeof basicEndOf> | null): Beside {
  if (lv.popped) return { kind: "popped" };
  if (lv.route === "basic") {
    if (lv.phase === "starting" && (sessionState === "requesting" || sessionState === "awaiting_consent" || sessionState === null)) return { kind: "consent" };
    if (lv.phase === "starting" || lv.phase === "on" || lv.phase === "lost") return { kind: "remote" };
    if (lv.phase === "failed" && (end === "declined" || end === "no_answer" || end === "busy")) return { kind: "ended", end };
  }
  if (avail.kind === "computer") return basic.can && !basic.setup && lv.phase === "off" ? { kind: "routes" } : { kind: "none" };
  if (lv.phase === "failed" && lv.errorKind === "player") return { kind: "decode", message: lv.message ?? "" };
  if (lv.route !== "basic" && (lv.phase === "starting" || lv.phase === "on" || lv.phase === "lost" || (lv.phase === "failed" && avail.kind === "ready"))) return { kind: "remote" };
  if (avail.kind === "ready") return pending ? { kind: "remote" } : { kind: "invite" };
  // Full control is not there: a device whose AxiHub shares its screen offers the two routes first.
  if (basic.can && !basic.setup) return { kind: "routes" };
  if (avail.kind === "loading" || avail.kind === "starting") return { kind: "none" };
  if (avail.kind === "unsupported" && basic.can) return { kind: "routes" };
  return { kind: "help", avail };
}

interface DeviceViewProps {
  d: DeskDevice;
  desk: DeskData;
  reply?: string;
  paper?: PaperId;
  thread?: string;
  compose?: boolean;
}

function DeviceView({ d, desk, reply, paper, thread, compose }: DeviceViewProps) {
  const live = useLiveStore();
  const lv = useLive(d.id);
  const self = useHub((s) => s.self);
  const avail = desk.avail(d.id);
  const [stopped, setStopped] = useState(false);
  const [setup, setSetup] = useState(false);
  const [linkOpen, setLinkOpen] = useState(false);
  const [linkKey, setLinkKey] = useState(0);
  const info = useRef({ name: d.name, kind: d.kind, model: d.model });
  useLayoutEffect(() => {
    info.current = { name: d.name, kind: d.kind, model: d.model };
  }, [d.name, d.kind, d.model]);
  const ready = avail.kind === "ready";
  const pending = ready && lv.phase === "off" && !stopped && !lv.popped && !lv.held && lv.route !== "basic";
  const basicCan = !!d.paired && d.state === "online" && availability(self, d.paired, "screen").state === "ready";
  const papers = papersFor(self, d.paired);
  const cur = currentPaper(papers, paper ?? lastPaper.get(d.id));
  const rail = cur !== "overview";
  useEffect(() => {
    if (papers.length) lastPaper.set(d.id, cur);
  }, [d.id, cur, papers.length]);

  // Start full control when the page opens (after the flight), and whenever it becomes available.
  useEffect(() => {
    if (!pending) return;
    let off = false;
    void flightOf(d.id).then(() => {
      if (!off) live.open(d.id, info.current, "full");
    });
    return () => {
      off = true;
    };
  }, [pending, d.id, live]);

  // Leaving the page stops the session, unless it is in its own window.
  useEffect(
    () => () => {
      if (!live.view(d.id).popped) live.close(d.id);
    },
    [live, d.id],
  );

  const stop = useCallback(() => {
    setStopped(true);
    live.close(d.id);
  }, [live, d.id]);
  const start = useCallback(
    (route: LiveRoute = "full") => {
      setStopped(false);
      if (route === "basic") {
        // A new request: whatever ended before goes.
        live.close(d.id);
        setSetup(false);
      }
      live.open(d.id, info.current, route);
    },
    [live, d.id],
  );

  // Switching papers: the device flies from its old place to its new one, the paper rises into place.
  const pageRef = useRef<HTMLElement>(null);
  const shown = useRef(cur);
  useLayoutEffect(() => {
    if (shown.current === cur) return;
    shown.current = cur;
    const page = pageRef.current;
    const from = flipFrom;
    flipFrom = null;
    if (!page || reducedMotion()) {
      const ws = page?.querySelector<HTMLElement>(".ws, .sheet");
      ws?.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 150, easing: "ease" });
      return;
    }
    // After the stage has laid itself out for the new place (its own layout effect, then a re-render).
    requestAnimationFrame(() => {
      const obj = page.querySelector<HTMLElement>(".stage-obj .dv");
      if (obj && from) {
        const last = obj.getBoundingClientRect();
        if (last.width > 0) {
          obj.style.transformOrigin = "0 0";
          const s = springEl(obj, { x: from.left - last.left, y: from.top - last.top, scaleX: from.width / last.width, scaleY: from.height / last.height }, { preset: "smooth" });
          void s.to({ x: 0, y: 0, scaleX: 1, scaleY: 1 }).then(() => {
            if (s.settled()) obj.style.transform = "";
          });
        }
      }
      const ws = page.querySelector<HTMLElement>(".ws, .sheet");
      if (ws) {
        const w = springEl(ws, { y: 10, opacity: 0 }, { preset: "smooth" });
        void w.to({ y: 0, opacity: 1 }).then(() => {
          if (w.settled()) ws.style.transform = "";
        });
      }
    });
  }, [cur]);

  const basic: BasicState = { can: basicCan, setup };
  const stage = (
    <Stage
      key="stage"
      d={d}
      desk={desk}
      avail={avail}
      lv={lv}
      pending={pending}
      rail={rail}
      basic={basic}
      onStop={stop}
      onStart={start}
      onSetup={() => {
        live.close(d.id);
        setSetup(true);
      }}
      onBasicFromHelp={() => setSetup(false)}
    />
  );
  return (
    <section ref={pageRef} className={`page dview${rail ? " dview--paper" : ""}`} data-paper={cur} aria-labelledby="dv-h">
      {rail ? <PaperHead key="head" d={d} lv={lv} /> : null}
      {stage}
      {rail ? (
        <div key="ws" className="ws" id="ws" role="tabpanel" aria-labelledby={`tab-${cur}`}>
          {cur === "messages" ? <MessagesPaper d={d} thread={thread} compose={compose} /> : cur === "calls" ? <CallsPaper d={d} /> : <FilesPaper d={d} />}
        </div>
      ) : (
        <div key="sheet" className="sheet" id="ws" {...(papers.length ? { role: "tabpanel", "aria-labelledby": "tab-overview" } : {})}>
          {d.paired ? (
            <>
              <ActionsCard
                d={d}
                desk={desk}
                avail={avail}
                live={lv}
                basic={basicCan}
                onSendLink={() => {
                  setLinkKey((k) => k + 1);
                  setLinkOpen(true);
                }}
              />
              <NotificationsCard d={d} desk={desk} replyKey={reply} />
              <MessagesCard d={d} />
              <CallsCard d={d} />
              <PlayingCard d={d} />
              <ClipboardCard d={d} />
              <FilesCard d={d} desk={desk} />
              <DeviceSettingsCard d={d} />
            </>
          ) : (
            <section className="card" aria-labelledby="c-t">
              <div className="card-h">
                <h2 id="c-t">Screen test</h2>
              </div>
              <p className="sub">This device is addressed by its Android connection only ({d.id.slice(4)}), for testing the live screen in a debug build. It is not paired, so nothing else syncs.</p>
            </section>
          )}
        </div>
      )}
      {d.paired ? <SendLinkDialog key={linkKey} d={d} open={linkOpen} onClose={() => setLinkOpen(false)} /> : null}
    </section>
  );
}

/** With a paper open, the head folds into one line so the paper gets the height (spec 1.4). */
function PaperHead({ d, lv }: { d: DeskDevice; lv: LiveView }) {
  const { back } = useNav();
  return (
    <div className="pp-head">
      <button className="backlink" type="button" onClick={back}>
        <Icon name="back" size={18} />
        All devices
      </button>
      <h1 id="dv-h" className="h-hero">
        {d.name}
      </h1>
      <StatusWords d={d} lv={lv} />
    </div>
  );
}

// ---------------------------------------------------------------- the paper switcher (top bar)

/** The device page's papers in the top bar, centred (spec 1.2). Nothing for a device with only the Overview. */
export function PaperSwitcher({ id, paper }: { id: string; paper?: PaperId }) {
  const { go } = useNav();
  const self = useHub((s) => s.self);
  const device = useHub((s) => s.paired.find((p) => p.id === id) ?? null);
  const threads = useHub((s) => s.smsThreads[id]);
  const history = useHub((s) => s.callHistory[id]);
  const seenAt = useHub((s) => s.callsSeenAt[id]);
  const now = useNow(60_000);
  const papers = papersFor(self, device);
  const cur = currentPaper(papers, paper ?? lastPaper.get(id));
  const track = useRef<HTMLDivElement>(null);
  const thumb = useRef<HTMLSpanElement>(null);
  const placed = useRef(false);
  const unread = (threads ?? []).reduce((n, t) => n + t.unread, 0);
  const missed = missedSince(history, seenAt ?? now - 86_400_000).length;
  const count = (p: PaperId) => (p === "messages" ? unread : p === "calls" ? missed : 0);
  const open = useCallback((p: PaperId) => openPaper(go, id, p), [go, id]);

  // The thumb slides to the chosen paper (snappy); the first placement jumps.
  useLayoutEffect(() => {
    const on = track.current?.querySelector<HTMLElement>('[aria-selected="true"]');
    const th = thumb.current;
    if (!on || !th) return;
    th.style.width = `${on.offsetWidth}px`;
    const x = on.offsetLeft - 4;
    const s = springEl(th, { x }, { preset: "snappy" });
    if (!placed.current || reducedMotion()) {
      s.jump({ x });
      placed.current = true;
    } else void s.to({ x });
  });

  // Ctrl+1..4 open a paper from anywhere on the page.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || !/^[1-9]$/.test(e.key)) return;
      const p = papers[Number(e.key) - 1];
      if (!p) return;
      e.preventDefault();
      open(p);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [papers, open]);

  if (!papers.length) return null;
  return (
    <div
      className="papers"
      role="tablist"
      aria-label="Pages of this device"
      ref={track}
      onKeyDown={(e) => {
        if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
        e.preventDefault();
        const i = papers.indexOf(cur);
        const next = papers[(i + (e.key === "ArrowRight" ? 1 : -1) + papers.length) % papers.length]!;
        open(next);
        window.requestAnimationFrame(() => track.current?.querySelector<HTMLElement>(`[data-paper="${next}"]`)?.focus());
      }}
    >
      <span className="thumb" ref={thumb} aria-hidden="true" />
      {papers.map((p, i) => {
        const n = count(p);
        return (
          <button
            key={p}
            type="button"
            role="tab"
            id={`tab-${p}`}
            data-paper={p}
            aria-selected={p === cur}
            aria-controls="ws"
            tabIndex={p === cur ? 0 : -1}
            title={`${PAPER_LABELS[p]} (Ctrl+${i + 1})`}
            onClick={() => open(p)}
          >
            {PAPER_LABELS[p]}
            {n ? (
              <em className="tnum" aria-label={p === "messages" ? `${n} unread` : `${n} missed`}>
                {n}
              </em>
            ) : null}
          </button>
        );
      })}
    </div>
  );
}

// ---------------------------------------------------------------- the stage

/** "today at 19:12", "Tue at 19:12", "2 Oct". */
function sinceLong(t: number): string {
  const s = sinceWords(t) ?? "";
  if (/^\d\d:\d\d$/.test(s)) return `today at ${s}`;
  if (/^[A-Z][a-z]{2}$/.test(s)) return `${s} at ${formatClock(t)}`;
  return s;
}

function StatusWords({ d, lv }: { d: DeskDevice; lv: LiveView }) {
  const parts: React.ReactNode[] = [];
  if (d.state === "offline") {
    parts.push(
      <span key="a">
        <Icon name="moon" size={16} />
        Asleep{d.lastSeen ? ` since ${sinceLong(d.lastSeen)}` : ""}
      </span>,
    );
    if (d.network) parts.push(<span key="n">Last seen on {d.network}</span>);
  } else if (d.state === "connecting") {
    parts.push(
      <span key="c">
        <span className="dotoff" aria-hidden="true" />
        Connecting
      </span>,
    );
  } else if (d.paired) {
    parts.push(
      <span key="l">
        <span className="dotlive" aria-hidden="true" />
        {d.path === "relay" ? "Connected through the relay" : "Connected directly"}
        {d.rtt !== null ? ` · ${Math.round(d.rtt)} ms` : ""}
      </span>,
    );
    if (d.battery)
      parts.push(
        <span key="b" className="tnum">
          {d.battery.level}% battery{d.battery.charging ? ", charging" : ""}
        </span>,
      );
    if (d.network) parts.push(<span key="n">{d.network}</span>);
  } else {
    parts.push(<span key="t">Screen test</span>);
  }
  if (d.modelName) parts.push(<span key="m">{d.modelName}</span>);
  if (lv.popped)
    parts.push(
      <span key="s" className="live-word">
        <Icon name="popout" size={16} />
        In its own window
      </span>,
    );
  else if (lv.phase === "on")
    parts.push(
      <span key="s" className="live-word">
        <Icon name="screen" size={16} />
        Showing its screen{lv.route === "basic" ? " · touch only" : ""}
      </span>,
    );
  return <p className="statusline">{parts}</p>;
}

interface StageProps {
  d: DeskDevice;
  desk: DeskData;
  avail: ScreenAvail;
  lv: LiveView;
  pending: boolean;
  /** In a paper's rail: the device alone, its keys, what plays. */
  rail: boolean;
  basic: BasicState;
  onStop: () => void;
  onStart: (route?: LiveRoute) => void;
  onSetup: () => void;
  onBasicFromHelp: () => void;
}

const SIDE_W = 292;
const ROUTES_W = 320;
const SIDE_GAP = 44;

function Stage({ d, desk, avail, lv, pending, rail, basic, onStop, onStart, onSetup, onBasicFromHelp }: StageProps) {
  const { back } = useNav();
  const live = useLiveStore();
  const views = useLiveViews();
  const { screen } = useHubContext();
  const session = useHub((s) => s.screenSessions[d.id] ?? null);
  const toast = useToast();
  const fxs = useFx();
  const drop = useDrop();
  const winW = useWindowWidth();
  const oneCol = winW < 1100 && !rail;
  const sceneRef = useRef<HTMLDivElement>(null);
  const headRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const [headH, setHeadH] = useState(120);
  const [how, setHow] = useState(false);
  useLayoutEffect(() => {
    const el = sceneRef.current;
    if (!el) return;
    const m = () => {
      setSize((s) => (s && s.w === el.clientWidth && s.h === el.clientHeight ? s : { w: el.clientWidth, h: el.clientHeight }));
      if (headRef.current) setHeadH(headRef.current.offsetHeight);
    };
    m();
    const ro = new ResizeObserver(m);
    ro.observe(el);
    if (headRef.current) ro.observe(headRef.current);
    return () => ro.disconnect();
  }, []);

  const end = lv.route === "basic" && lv.phase === "failed" ? basicEndOf(session?.error) : null;
  const viewOnly = lv.route === "basic" && session?.control === "none";
  const full = besideOf(avail, lv, pending, basic, session && session.state !== "ended" ? session.state : null, end);
  // In a paper's rail the device stands alone: no invitation, routes or help (they live on the Overview).
  const beside: Beside = rail ? (full.kind === "remote" ? full : { kind: "none" }) : full;
  const ctl = beside.kind === "remote";
  const invite = beside.kind === "invite" || beside.kind === "routes";
  const helpLike = beside.kind === "help" || beside.kind === "popped" || beside.kind === "decode" || beside.kind === "consent" || beside.kind === "ended";
  const W = size?.w ?? 800;
  // In one column the stage's height comes from its minimum (620 px, 560 below 640), not from what stands
  // in it, so a help card in the flow cannot feed back into the object's size.
  const H = oneCol ? Math.max(360, (winW < 640 ? 560 : 620) - headH) : (size?.h ?? 600);
  const sideW = beside.kind === "routes" ? ROUTES_W : SIDE_W;
  const side = (ctl || invite) && W >= 720;
  const ctlH = (ctl || invite) && !side ? (ctl ? (rail ? 150 : 210) : beside.kind === "routes" ? 300 : 150) : 0;
  const k1 = measure(d, 1);
  // In one column the stage grows to hold what stands under the device, so the device keeps a useful size.
  const availH = Math.max(oneCol ? 230 : 160, H - ctlH - (rail ? 28 : 56));
  const availW = helpLike && W >= 760 ? W * 0.44 : side ? W - sideW - SIDE_GAP - 64 : W - (rail ? 32 : 48);
  let k = Math.min(availH / k1.h, availW / k1.w);
  if (d.kind === "phone") k = Math.min(k, 760 / k1.h);
  k = Math.max(2, k);
  const g = measure(d, k);
  let x: number;
  let cx: number;
  if (helpLike && W >= 760) {
    cx = W * 0.27;
    x = cx - g.w / 2;
  } else if (side) {
    x = (W - (g.w + SIDE_GAP + sideW)) / 2;
    cx = x + g.w / 2;
  } else {
    cx = W / 2;
    x = cx - g.w / 2;
  }
  const y = Math.max(12, (H - ctlH - 40 - g.h) * 0.4);
  const deskTop = y + g.h - 10;

  // The remote beside the device, vertically centred on it but kept inside the stage.
  const remoteRef = useRef<HTMLDivElement>(null);
  const routesRef = useRef<HTMLDivElement>(null);
  const sideTop = Math.max(0, y + g.h * 0.5 - 212);
  useLayoutEffect(() => {
    for (const r of [remoteRef.current, routesRef.current]) {
      if (!r || !side) continue;
      const top = Math.max(0, Math.min(y + g.h * 0.5 - r.offsetHeight / 2, H - r.offsetHeight - 8));
      r.style.top = `${top}px`;
    }
  });

  // Below the device in one column: the scene grows to hold what stands under it.
  const minH = oneCol ? Math.max(y + g.h + 40, ctl || invite ? y + g.h + 26 + ctlH + 24 : 0) : undefined;
  // A help card beside the device can be taller than the stage in one column: the stage grows to hold it,
  // so it never lies over the cards below (the prototype let it overlap).
  useLayoutEffect(() => {
    const sc = sceneRef.current;
    if (!sc) return;
    const help = sc.querySelector<HTMLElement>(":scope > div > .help");
    const holder = help?.parentElement;
    if (!oneCol) {
      sc.style.minHeight = "";
      if (sc.parentElement) sc.parentElement.style.minHeight = "";
      return;
    }
    // In one column the scene's height is its content's: at least the stage's minimum under the head.
    const fill = (winW < 640 ? 560 : 620) - headH;
    const need = help && holder && getComputedStyle(holder).position === "absolute" ? holder.offsetTop + help.offsetHeight + 24 : 0;
    // The remote or the invitation under the device: its real height, not an estimate.
    const under = sc.querySelector<HTMLElement>(":scope > .controls--below");
    const needUnder = under ? under.offsetTop + under.offsetHeight + 24 : 0;
    const sceneMin = Math.max(minH ?? 0, need, needUnder, fill);
    sc.style.minHeight = `${sceneMin}px`;
    // The grid row does not follow the scene's minimum through the stage's flex column on its own: give the
    // stage its height too, so the sheet starts below whatever stands under the device.
    const stage = sc.parentElement;
    if (stage) stage.style.minHeight = `${sceneMin + (headRef.current?.offsetHeight ?? 0)}px`;
  });
  const others = Object.entries(views)
    .filter(([id, v]) => v.popped && id !== d.id)
    .map(([id]) => desk.byId[id]?.name ?? "another device");

  const besideNode = (() => {
    const flowStyle: CSSProperties | undefined = W >= 760 ? { left: W * 0.5, top: Math.max(0, y - 10) } : { marginTop: y + g.h + 40, marginLeft: 16, marginRight: 16 };
    const wide = W >= 760;
    const wrap = (node: React.ReactNode) => <div style={wide ? { position: "absolute", ...flowStyle, width: "min(400px, 44%)", zIndex: 4 } : flowStyle}>{node}</div>;
    switch (beside.kind) {
      case "popped":
        return wrap(<PoppedCard d={d} others={others} side={false} onForward={() => live.bringForward(d.id)} onHere={() => void live.closePopout(d.id).then(() => onStart(lv.route ?? "full"))} onClose={() => void live.closePopout(d.id)} />);
      case "decode":
        return wrap(<DecodeHelp d={d} message={beside.message} side={false} viewerBusy={false} onViewer={() => void screen.start(d.id).catch((err) => toast({ bad: true, icon: "warn", title: "The viewer didn’t open", text: errorMessage(err) }))} />);
      case "consent":
        return wrap(<ConsentCards d={d} session={session} side={false} onCancel={onStop} />);
      case "ended":
        return wrap(<BasicEndedCard d={d} end={beside.end} side={false} onAgain={() => onStart("basic")} onSetup={onSetup} />);
      case "help":
        return <HelpFor d={d} avail={beside.avail} style={flowStyle} wide={wide} onBasic={basic.can ? onBasicFromHelp : undefined} />;
      default:
        return null;
    }
  })();

  return (
    <div className={`stage${rail ? " stage--rail" : ""}`}>
      {rail ? null : (
        <div className="stage-head" ref={headRef}>
          <button className="backlink" type="button" onClick={back}>
            <Icon name="back" size={18} />
            All devices
          </button>
          <h1 id="dv-h" className="h-hero">
            {d.name}
          </h1>
          <StatusWords d={d} lv={lv} />
        </div>
      )}
      <div className="stage-scene" ref={sceneRef}>
        <div className="scene-desk" aria-hidden="true" style={{ top: deskTop }} />
        <StageObject rail={rail} d={d} desk={desk} k={k} x={x} y={y} lv={lv} pending={pending} viewOnly={viewOnly} consent={beside.kind === "consent" || (rail && full.kind === "consent")} sent={fxs.sent[d.id]} hop={fxs.hop[d.id] ?? 0} dropOver={drop.active && drop.over === d.id} dropActive={drop.active} cx={cx} onAskAgain={() => onStart("basic")} />
        {ctl ? (
          <Remote
            innerRef={remoteRef}
            name={d.name}
            noun={kindNoun(d.kind)}
            view={lv}
            side={side}
            rail={rail}
            basic={lv.route === "basic"}
            viewOnly={viewOnly}
            canPop={lv.phase === "on" || lv.phase === "lost"}
            style={side ? { left: x + g.w + SIDE_GAP, top: sideTop } : { left: cx, top: y + g.h + 26 }}
            onMode={(m) => live.setMode(d.id, m)}
            onKey={(a) => live.action(d.id, a)}
            onSound={(on) => {
              live.setSound(d.id, on);
              if (on) live.enableAudio(d.id);
              toast({ icon: on ? "vol" : "voloff", title: on ? "Its sound plays on this PC" : `Its sound plays on the ${kindNoun(d.kind)}`, timeout: 3000 });
            }}
            onDark={(on) => {
              live.setDark(d.id, on);
              toast({ icon: "eyeoff", title: on ? `${d.name}’s own screen stays dark` : `${d.name}’s own screen is on again`, timeout: 3000 });
            }}
            onPop={() =>
              void live
                .popOut(d.id, { name: d.name, kind: d.kind, model: d.model })
                .then(() => toast({ icon: "popout", title: `${d.name}’s screen is in its own window`, text: "It keeps running when you leave this page.", timeout: 3500 }))
                .catch((err) => toast({ bad: true, icon: "warn", title: "The window didn’t open", text: errorMessage(err) }))
            }
            onStop={onStop}
            onFull={onSetup}
            onHowControl={() => setHow(true)}
          />
        ) : null}
        {beside.kind === "invite" ? (
          <div className={`invite ${side ? "controls--side" : "controls--below"}`} style={side ? { left: x + g.w + SIDE_GAP, top: Math.max(0, y + g.h * 0.5 - 90) } : { left: cx, top: y + g.h + 26 }}>
            <h2 className="h-title">See and use its screen</h2>
            <p className="meta" style={{ fontSize: 14 }}>
              Over {avail.kind === "ready" && avail.connection === "usb" ? "USB" : "Wi-Fi"}. Your pointer and keyboard go to the {kindNoun(d.kind)}.
            </p>
            <Btn kind="primary" size="lg" icon="screen" onClick={() => onStart("full")}>
              Show its screen
            </Btn>
          </div>
        ) : null}
        {beside.kind === "routes" ? (
          <RoutesCard innerRef={routesRef} d={d} side={side} style={side ? { left: x + g.w + SIDE_GAP, top: Math.max(0, y + g.h * 0.5 - 150) } : { left: cx, top: y + g.h + 26 }} onBasic={() => onStart("basic")} onSetup={onSetup} />
        ) : null}
        {besideNode}
      </div>
      {rail ? (
        <div className="rail-x">
          <RailMini d={d} />
        </div>
      ) : null}
      <ShowMeHowDialog d={d} open={how} onClose={() => setHow(false)} />
    </div>
  );
}

function HelpFor({ d, avail, style, wide, onBasic }: { d: DeskDevice; avail: ScreenAvail; style: CSSProperties; wide: boolean; onBasic?: () => void }) {
  const dev = useScreen((s) => s.snapshot?.devices[d.id] ?? null);
  const wrap = (node: React.ReactNode) => <div style={wide ? { position: "absolute", ...style, width: "min(400px, 44%)", zIndex: 4 } : style}>{node}</div>;
  switch (avail.kind) {
    case "connect":
      return wrap(avail.route === "cable" ? <CableHelp d={d} dev={dev} side={false} onBasic={onBasic} /> : <WirelessHelp d={d} dev={dev} side={false} onBasic={onBasic} />);
    case "allow":
      return wrap(<AllowHelp d={d} connection={avail.connection} action={dev?.readiness.state === "unauthorized" ? dev.readiness.action : ""} side={false} />);
    case "tools":
      return wrap(<ToolsHelp d={d} side={false} />);
    case "adb":
      return wrap(<AdbHelp side={false} />);
    case "problem":
      return wrap(<ProblemHelp d={d} summary={avail.summary} action={avail.action} side={false} />);
    case "unsupported":
      return wrap(<UnsupportedHelp d={d} message={avail.message} side={false} />);
    default:
      return null;
  }
}

// ---------------------------------------------------------------- the device on the stage, with its live screen

interface StageObjectProps {
  /** In a paper's rail: no control hint (there is no room for it beside the small device). */
  rail: boolean;
  d: DeskDevice;
  desk: DeskData;
  k: number;
  x: number;
  y: number;
  cx: number;
  lv: LiveView;
  pending: boolean;
  /** Basic view without control on the device: clicks do nothing, no hover ring. */
  viewOnly: boolean;
  /** Waiting for Allow on the device: the face says where to look. */
  consent: boolean;
  sent: { file: string } | undefined;
  hop: number;
  dropOver: boolean;
  dropActive: boolean;
  onAskAgain: () => void;
}

/** Re-renders every second while `on` (a call's duration ticking on the face). */
function useSecondTick(on: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [on]);
  return now;
}

function StageObject({ rail, d, desk, k, x, y, cx, lv, pending, viewOnly, consent, sent, hop, dropOver, dropActive, onAskAgain }: StageObjectProps) {
  const live = useLiveStore();
  const liveRef = useRef<HTMLDivElement>(null);
  const screenRef = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const wakeRef = useRef<HTMLDivElement>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const [hover, setHover] = useState(false);
  const [focus, setFocus] = useState(false);
  const here = !lv.popped && lv.phase !== "off";
  const playing = lv.phase === "on";
  const controllable = playing && !viewOnly;
  const picture = lv.phase === "on" || ((lv.phase === "lost" || lv.phase === "failed") && lv.wake > 0);
  const g = measure(d, k);
  const now = useSecondTick(!!desk.callFace(d.id, 0));
  const call = desk.callFace(d.id, now);
  useRing(body, !!desk.ringing[d.id]);
  useHop(body, hop);

  // The session's canvas lives in the glass while the session runs here.
  useLayoutEffect(() => {
    const host = liveRef.current;
    const canvas = here ? live.canvasOf(d.id) : null;
    if (!host) return;
    if (canvas && canvas.parentElement !== host) host.appendChild(canvas);
    if (!canvas) host.replaceChildren();
    // View only: the picture takes no input.
    if (canvas) canvas.style.pointerEvents = viewOnly ? "none" : "";
  });

  // Screen readers and keyboard: the live screen is a focusable application region.
  useEffect(() => {
    const canvas = here ? live.canvasOf(d.id) : null;
    if (!canvas) return;
    canvas.setAttribute("role", "application");
    canvas.setAttribute("aria-label", viewOnly ? `${d.name}’s screen, view only.` : `${d.name}’s screen. Click or press Enter to control it; your keyboard then goes to the ${kindNoun(d.kind)}. Press Escape twice to stop.`);
    canvas.tabIndex = controllable ? 0 : -1;
    let lastEsc = 0;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      const now = Date.now();
      if (now - lastEsc < 600) {
        e.preventDefault();
        e.stopImmediatePropagation();
        canvas.blur();
        lastEsc = 0;
        return;
      }
      lastEsc = now;
      // A single Escape is Android's Back (in touch mode the player would send the Escape key instead).
      if (live.view(d.id).mode === "touch" || live.view(d.id).route === "basic") {
        e.preventDefault();
        e.stopImmediatePropagation();
        live.action(d.id, "back");
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.key === "Escape" && live.view(d.id).mode === "touch") e.stopImmediatePropagation();
    };
    const onFocus = () => setFocus(true);
    const onBlur = () => setFocus(false);
    canvas.addEventListener("keydown", onKey, true);
    canvas.addEventListener("keyup", onKeyUp, true);
    canvas.addEventListener("focus", onFocus);
    canvas.addEventListener("blur", onBlur);
    return () => {
      canvas.removeEventListener("keydown", onKey, true);
      canvas.removeEventListener("keyup", onKeyUp, true);
      canvas.removeEventListener("focus", onFocus);
      canvas.removeEventListener("blur", onBlur);
    };
  }, [here, controllable, viewOnly, live, d.id, d.name, d.kind]);

  // The wake: the stream fades and scales up from 98.5% while a white layer fades from 22% to 0.
  const wake = lv.wake;
  const lastWake = useRef(wake);
  useLayoutEffect(() => {
    if (wake === lastWake.current) return;
    lastWake.current = wake;
    const host = liveRef.current;
    const w = wakeRef.current;
    if (!host || !w || reducedMotion()) return;
    const s = springEl(host, { opacity: 0, scale: 0.985 }, { preset: "smooth" });
    s.jump({ opacity: 0, scale: 0.985 });
    void s.to({ opacity: 1, scale: 1 }).then(() => {
      if (s.settled()) {
        host.style.transform = "";
      }
    });
    const f = springEl(w, { opacity: 0.22 }, { preset: "smooth" });
    f.jump({ opacity: 0.22 });
    void f.to({ opacity: 0 });
  }, [wake]);

  // Touch mode: the pointer is drawn as a fingertip on the screen, and a press shows a ripple.
  const touch = lv.mode === "touch" || lv.route === "basic";
  const onMove = (e: React.PointerEvent) => {
    const t = tipRef.current;
    const s = screenRef.current;
    if (!t || !s || !touch || !controllable) return;
    const r = s.getBoundingClientRect();
    t.style.left = `${e.clientX - r.left}px`;
    t.style.top = `${e.clientY - r.top}px`;
  };
  const onDown = (e: React.PointerEvent) => {
    const s = screenRef.current;
    if (!s || !touch || !controllable || e.button !== 0) return;
    const r = s.getBoundingClientRect();
    const rip = document.createElement("span");
    rip.className = "ripple";
    rip.style.left = `${e.clientX - r.left}px`;
    rip.style.top = `${e.clientY - r.top}px`;
    s.appendChild(rip);
    window.setTimeout(() => rip.remove(), 460);
    tipRef.current?.classList.add("down");
  };
  const onUp = () => tipRef.current?.classList.remove("down");

  // The face: carried file, transfer, a call, ringing, waiting for Allow, its own window, starting, stopped.
  let ctx: FaceCtx = {};
  if (dropActive) ctx = desk.drop(d.id).ok ? { mode: "drop", over: dropOver } : { mode: "refuse", reason: d.state === "offline" ? "Asleep" : "Can’t receive" };
  else if (sent) ctx = { mode: "sent", file: sent.file };
  else if (desk.moving(d.id)) ctx = { mode: "receiving", progress: desk.moving(d.id)!.progress, file: desk.moving(d.id)!.name };
  else if (call && call.mode === "call") ctx = call;
  else if (desk.ringing[d.id]) ctx = { mode: "ringing" };
  else if (consent) ctx = { mode: "consent" };
  else if (lv.popped) ctx = { mode: "popped" };
  else if (lv.phase === "starting" || pending) ctx = { mode: "starting" };
  else if (lv.phase === "lost" || (lv.phase === "failed" && lv.route !== "basic")) ctx = { mode: "lost", reason: lv.message ?? undefined };
  else if (call) ctx = call;

  const hint = !controllable || rail ? null : focus ? (
    lv.pointerLocked ? (
      <>
        <Icon name="mouse" size={16} />
        Your mouse and keyboard go to {d.name} · <kbd>Esc</kbd> to get the pointer back
      </>
    ) : (
      <>
        <Icon name="keyboard" size={16} />
        Your keyboard goes to {d.name} · <kbd>Esc</kbd> <kbd>Esc</kbd> to stop
      </>
    )
  ) : hover ? (
    <>
      <Icon name={touch ? "touch" : "mouse"} size={16} />
      Click to control {d.name}
    </>
  ) : null;

  const fs = Math.max(11, Math.min(15, g.screen.w / 19));
  // On a small glass (a phone in a narrow window) the overlays keep their title and button only.
  const lostCls = g.screen.w < 150 ? "lost is-tight" : "lost";
  // Basic view that the device stopped sharing: shown as lost, with Ask again (spec 6.5).
  const basicStopped = lv.route === "basic" && lv.phase === "failed" && lv.wake > 0;
  const overlay = (
    <>
      <div className="wake" ref={wakeRef} />
      {touch && controllable ? <div className={`fingertip${hover ? " on" : ""}`} ref={tipRef} /> : null}
      {lv.phase === "lost" && !lv.popped ? (
        <div className={lostCls} role="alert" style={{ fontSize: fs }}>
          <b>The screen stopped</b>
          <span>
            {lv.message ?? `${d.name} stopped answering.`} {lv.retryIn !== null ? `Trying again in ${lv.retryIn} s.` : ""}
          </span>
          <button className="btn btn--sm" type="button" onClick={() => live.retry(d.id)}>
            <Icon name="refresh" size={16} />
            Try now
          </button>
        </div>
      ) : null}
      {basicStopped && !lv.popped ? (
        <div className={lostCls} role="alert" style={{ fontSize: fs }}>
          <b>The screen stopped</b>
          <span>{d.name} stopped sharing.</span>
          <button className="btn btn--sm" type="button" onClick={onAskAgain}>
            <Icon name="refresh" size={16} />
            Ask again
          </button>
        </div>
      ) : null}
      {lv.phase === "failed" && !lv.popped && lv.errorKind !== "player" && lv.route !== "basic" ? (
        <div className={lostCls} role="alert" style={{ fontSize: fs }}>
          <b>Couldn’t get the screen back</b>
          <span>{lv.message ?? ""}</span>
          <button className="btn btn--sm" type="button" onClick={() => live.retry(d.id)}>
            <Icon name="refresh" size={16} />
            Try again
          </button>
        </div>
      ) : null}
      {playing && lv.asleep ? (
        <div className={lostCls} style={{ fontSize: fs, background: "rgba(5,5,6,.6)" }}>
          <Icon name="moon" size={22} />
          <b>Its screen is off</b>
          <span>{d.name} went to sleep. Nothing changes here until it wakes.</span>
          <button className="btn btn--sm" type="button" onClick={() => live.action(d.id, "power")}>
            <Icon name="power" size={16} />
            Wake it
          </button>
        </div>
      ) : null}
    </>
  );

  return (
    <>
      <div
        className={`stage-obj${controllable ? " can-control" : ""}${hover && controllable ? " is-hover" : ""}${focus && controllable ? " is-focus" : ""}${touch ? " is-touch" : " is-mouse"}`}
        style={{ left: x, top: y }}
        data-drop={d.self ? undefined : d.id}
      >
        <Device
          device={d}
          k={k}
          bodyRef={body}
          screenRef={screenRef}
          liveRef={liveRef}
          isLive={picture}
          off={d.state === "offline" && !ctx.mode}
          face={<Face d={d} data={desk.face(d.id)} ctx={ctx} glass={{ w: g.screen.w, h: g.screen.h }} />}
          overlay={overlay}
          screenProps={{
            className: `${picture ? "" : "is-dim"}${lv.phase === "lost" || lv.phase === "failed" ? " frozen" : ""}`,
            onPointerEnter: () => setHover(true),
            onPointerLeave: () => setHover(false),
            onPointerMove: onMove,
            onPointerDown: onDown,
            onPointerUp: onUp,
          }}
        />
      </div>
      {/* Above the device when there is room; otherwise inside the top of its glass, never off the stage. */}
      <div className={`ctl-hint${hint ? " on" : ""}${y >= 50 ? " above" : ""}`} role="status" style={{ left: cx, top: y >= 50 ? y - 8 : y + g.screen.y + Math.max(10, g.screen.h * 0.04) }}>
        {hint}
      </div>
    </>
  );
}

// ---------------------------------------------------------------- send a link

function SendLinkDialog({ d, open, onClose }: { d: DeskDevice; open: boolean; onClose: () => void }) {
  const { api, store } = useHubContext();
  const toast = useToast();
  const lastClip = useHub((s) => s.lastClipboard);
  // A link copied a moment ago is the likely one to send.
  const [text, setText] = useState(() => (lastClip?.kind === "text" && lastClip.text && /^(https?:\/\/|www\.)/i.test(lastClip.text.trim()) ? lastClip.text.trim() : ""));
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const submit = async (e?: FormEvent) => {
    e?.preventDefault();
    const v = text.trim();
    if (!v) return setErr("Type or paste a link, or a short piece of text.");
    setBusy(true);
    try {
      await api.send_link(d.id, v);
      store.addSentLink(d.id, v);
      onClose();
      toast({ icon: "link", title: `Sent to ${d.name}`, text: v, timeout: 3500 });
    } catch (e2) {
      setErr(errorMessage(e2));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      title={`Send a link to ${d.name}`}
      onEscape={onClose}
      actions={
        <>
          <Btn onClick={onClose}>Cancel</Btn>
          <Btn kind="primary" icon="send" busy={busy} onClick={() => void submit()}>
            Send
          </Btn>
        </>
      }
    >
      <p>It opens on {d.name}, or waits in a notification there.</p>
      <form onSubmit={(e) => void submit(e)}>
        <input className={`field${err ? " is-bad" : ""}`} value={text} onChange={(e) => setText(e.target.value)} aria-label="Link or text" placeholder="https://…" autoFocus data-autofocus />
      </form>
      {err ? (
        <p className="fielderr" role="alert">
          {err}
        </p>
      ) : null}
    </Dialog>
  );
}
