/**
 * Home: your devices (DESIGN.md 6 and 7.1). A room seen from your chair: awake devices stand on the desk,
 * asleep ones rest on the wall shelf, unread notifications lie on the desk under their own device, and the
 * footprint is where a new device will stand. Below 640 px the desk becomes shelves, one device per row.
 *
 * Phase 3 (spec/phase3.md 8): a phone's unread texts lie there with its notifications, the newest item on top,
 * a text as a person (a round avatar) whose Reply opens the conversation; a phone with a call ringing rocks and
 * its face says who calls (or how long the call has run).
 */
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { errorMessage } from "../../api/contract";
import { deskItems, deskItemWords, newWords, type DeskItem as DeskSlipItem } from "../../lib/desk3";
import { useDrop } from "../../app/drop";
import { useFx } from "../../app/fx";
import { useNav } from "../../app/nav";
import { useSend } from "../../app/send";
import { useLiveStore, useLiveViews } from "../../live/context";
import type { LiveView } from "../../live/liveStore";
import { reducedMotion, springEl } from "../../motion/spring";
import { useHubContext } from "../../state/hub";
import { SELF_ID, type DeskDevice } from "../../tabletop/deskDevice";
import { Device } from "../../tabletop/Device";
import { Face, type FaceCtx } from "../../tabletop/Face";
import { deskLayout, slipPlace, type DeskItem, type DeskLayout, type Slot } from "../../tabletop/layout";
import { useHop, useLift, useRing } from "../../tabletop/motion";
import { fitK, measure } from "../../tabletop/models";
import { useDesk, type DeskData } from "../../tabletop/useDesk";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { AppTileBox, StateLine, stateWords } from "../common";
import { formatClock } from "../../lib/format";
import "../../styles/p3-media.css";

const measureCtx = typeof document !== "undefined" ? document.createElement("canvas").getContext("2d") : null;
function textWidth(t: string, size: number): number {
  if (!measureCtx) return t.length * size * 0.55;
  measureCtx.font = `650 ${size}px "Bricolage Grotesque", "Segoe UI", sans-serif`;
  return measureCtx.measureText(t).width;
}

/** The face a device shows on the desk now: a carried file, a transfer, ringing, its own window, or its glance. */
export function deskFaceCtx(d: DeskDevice, desk: DeskData, live: LiveView | undefined, drop: { active: boolean; over: string | null }, sent: { file: string } | undefined, now: number = 0): FaceCtx {
  if (drop.active && !d.self) {
    const v = desk.drop(d.id);
    if (v.ok) return { mode: "drop", over: drop.over === d.id };
    return { mode: "refuse", reason: d.state === "offline" ? "Asleep" : "Can’t receive" };
  }
  if (sent) return { mode: "sent", file: sent.file };
  const m = desk.moving(d.id);
  if (m) return { mode: "receiving", progress: m.progress, file: m.name };
  // A call ringing on the phone says who calls; a call in progress its length (after the other states).
  const call = desk.callFace(d.id, now);
  if (call?.mode === "call") return call;
  if (desk.ringing[d.id]) return { mode: "ringing" };
  if (live?.popped) return { mode: "popped" };
  if (call) return call;
  return {};
}

/** The time, ticking every second only while `on` (a call's length on a face). */
function useSecondTick(on: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [on]);
  return now;
}

/** A device's unread texts and notifications, newest first (texts only while it is awake to have arrived). */
function slipItems(desk: DeskData, id: string): DeskSlipItem[] {
  return deskItems(desk.texts(id), desk.unread(id));
}

/** A slip's tile: the app's, or a round avatar with the person's initials for a text. */
function SlipTile({ item }: { item: DeskSlipItem }) {
  if (item.kind === "note") return <AppTileBox item={item.note} />;
  return (
    <span className="app app--av" aria-hidden="true">
      {item.text.initials || <Icon name="person" size={16} />}
    </span>
  );
}

/** One sentence with what matters now. */
function FindingLine({ desk }: { desk: DeskData }) {
  const bits: ReactNode[] = [];
  const sending = desk.devices.map((d) => ({ d, m: desk.moving(d.id) })).find((x) => x.m && x.m.transfer.direction === "outgoing");
  if (sending?.m)
    bits.push(
      <span key="s">
        Sending <b>{sending.m.name}</b> to {sending.d.name}
      </span>,
    );
  for (const d of desk.devices) {
    const n = d.state === "online" ? desk.unread(d.id).length : 0;
    const t = d.state === "online" ? desk.texts(d.id).length : 0;
    if (n || t)
      bits.push(
        <span key={`n${d.id}`}>
          <b>{d.name}</b> has {newWords(t, n)}
        </span>,
      );
  }
  const asleep = desk.devices.filter((d) => d.state === "offline");
  if (asleep.length === 1)
    bits.push(
      <span key="a">
        <b>{asleep[0]!.name}</b> is asleep
      </span>,
    );
  else if (asleep.length > 1) bits.push(<span key="a">{asleep.length} devices are asleep</span>);
  if (!desk.devices.length) return <p>Only this PC so far. Add your phone, tablet or another computer.</p>;
  if (!bits.length) return <p>Everything is connected</p>;
  return (
    <p>
      {bits.map((b, i) => (
        <span key={i}>
          {i ? " · " : ""}
          {b}
        </span>
      ))}
    </p>
  );
}

export function HomePage() {
  const desk = useDesk();
  return (
    <section className="page home" aria-labelledby="home-h">
      <div className="home-head">
        <h1 id="home-h" className="h-display">
          Your devices
        </h1>
        <FindingLine desk={desk} />
      </div>
      <DeskScene desk={desk} />
    </section>
  );
}

/** The desk scene. Also used by the first run, with only this PC and an accent footprint. */
export function DeskScene({ desk, firstRun }: { desk: DeskData; firstRun?: boolean }) {
  const sceneRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const el = sceneRef.current;
    if (!el) return;
    const measure = () => setSize((s) => (s && s.w === el.clientWidth && s.h === el.clientHeight ? s : { w: el.clientWidth, h: el.clientHeight }));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const items = useMemo<DeskItem<DeskDevice>[]>(() => {
    const out: DeskItem<DeskDevice>[] = [];
    if (desk.self) out.push({ device: desk.self });
    if (!firstRun) {
      for (const d of desk.devices) if (d.state !== "offline") out.push({ device: d });
      for (const d of desk.devices) if (d.state === "offline") out.push({ device: d, shelf: true });
    }
    out.push({ add: true });
    return out;
  }, [desk, firstRun]);
  const slipRoom = !firstRun && desk.devices.some((d) => d.state === "online" && slipItems(desk, d.id).length > 0);
  const layout = useMemo(() => (size ? deskLayout(size.w, size.h, items, { plateH: 70, slipH: slipRoom ? 96 : 30, textWidth }) : null), [size, items, slipRoom]);

  return (
    <div className={`scene${layout?.mode === "shelves" ? " shelves" : ""}`} ref={sceneRef} role="list" aria-label="Devices on your desk">
      {layout && size ? layout.mode === "shelves" ? <Shelves desk={desk} items={items} firstRun={firstRun} /> : <Desk desk={desk} layout={layout} W={size.w} H={size.h} firstRun={firstRun} /> : null}
    </div>
  );
}

// A slip may reach under this PC's placard or the footprint's words, never under another device (whose quick
// actions open below its placard on hover).
const slipClearOf = (s: Slot<DeskDevice>) => (s.item.add ? 84 : s.item.device?.self ? 48 : null);

function Desk({ desk, layout, W, H, firstRun }: { desk: DeskData; layout: DeskLayout<DeskDevice>; W: number; H: number; firstRun?: boolean }) {
  const views = useLiveViews();
  const drop = useDrop();
  const fxs = useFx();
  const shelfSlots = layout.slots.filter((s) => s.row === "shelf");
  return (
    <>
      <div className="scene-wall" aria-hidden="true" />
      <div className="scene-desk" aria-hidden="true" style={{ top: layout.horizon }} />
      {layout.shelfY !== null && shelfSlots.length ? (
        <div
          className="scene-shelf"
          aria-hidden="true"
          style={{
            top: layout.shelfY - 1,
            left: Math.min(...shelfSlots.map((s) => s.x)) - 40,
            width: Math.max(...shelfSlots.map((s) => s.x + s.w)) - Math.min(...shelfSlots.map((s) => s.x)) + 80,
          }}
        />
      ) : null}
      {/* Desk order for the keyboard: the desk's row (this PC first, the footprint last), then the shelf. */}
      {[...layout.slots.filter((s) => s.row === "desk"), ...layout.slots.filter((s) => s.row === "shelf")].map((sl) =>
        sl.item.add ? (
          <Footprint key="add" sl={sl} big={firstRun || desk.devices.length === 0} />
        ) : (
          <SlotView key={sl.item.device!.id} sl={sl} d={sl.item.device!} desk={desk} live={views[sl.item.device!.id]} drop={drop} sent={fxs.sent[sl.item.device!.id]} hop={fxs.hop[sl.item.device!.id] ?? 0} />
        ),
      )}
      {firstRun
        ? null
        : layout.slots
            .filter((sl) => sl.row === "desk" && sl.item.device && !sl.item.device.self && sl.item.device.state === "online")
            .map((sl) => {
              const d = sl.item.device!;
              const list = slipItems(desk, d.id);
              if (!list.length) return null;
              const place = slipPlace(sl, layout, H, slipClearOf, W);
              return place ? <Slips key={`n${d.id}`} d={d} list={list} place={place} /> : null;
            })}
    </>
  );
}

function SlotView({ sl, d, desk, live, drop, sent, hop }: { sl: Slot<DeskDevice>; d: DeskDevice; desk: DeskData; live: LiveView | undefined; drop: { active: boolean; over: string | null }; sent: { file: string } | undefined; hop: number }) {
  const { go } = useNav();
  const { api } = useHubContext();
  const liveStore = useLiveStore();
  const toast = useToast();
  const { pickAndSend, sendClipboard } = useSend();
  const { body, shadow, lift } = useLift();
  const [hot, setHot] = useState(false);
  const shelf = sl.row === "shelf";
  const avail = desk.avail(d.id);
  const unread = slipItems(desk, d.id);
  const now = useSecondTick(!!desk.callFace(d.id, 0) && !shelf);
  const ctx = deskFaceCtx(d, desk, live, drop, sent, now);
  const canReceive = !d.self && desk.drop(d.id).ok;
  const over = drop.over === d.id;
  const ringing = !!desk.ringing[d.id];
  useRing(body, ringing);
  useHop(body, hop);

  // A new notification or text: its tile drops into the face's stack with a 1.3x scale (bouncy).
  const newest = unread[0]?.key ?? null;
  const seenNewest = useRef(newest);
  useEffect(() => {
    if (newest === seenNewest.current) return;
    seenNewest.current = newest;
    if (!newest || reducedMotion()) return;
    const tile = body.current?.querySelector<HTMLElement>(".ft-app");
    if (!tile) return;
    const s = springEl(tile, { y: -10, scale: 1.3 }, { preset: "bouncy" });
    s.jump({ y: -10, scale: 1.3 });
    void s.to({ y: 0, scale: 1 });
  }, [newest, body]);

  useEffect(() => {
    if (drop.active) lift(canReceive ? (over ? 18 : 8) : 0);
    else lift(hot && !shelf ? 6 : hot ? 4 : 0);
  }, [drop.active, canReceive, over, hot, shelf, lift]);

  const open = () => go({ view: "device", id: d.id });
  const ring = async () => {
    try {
      if (ringing) await api.stop_ring(d.id);
      else await api.ring(d.id);
    } catch (err) {
      toast({ bad: true, icon: "warn", title: `Couldn’t ring ${d.name}`, text: errorMessage(err), wrap: true });
    }
  };
  const onKey = (e: KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "v" && !d.self) {
      e.preventDefault();
      if (canReceive) void sendClipboard(d.id, d.name);
      else toast({ icon: "moon", title: `${d.name} is asleep`, text: "Sending needs it awake." });
    }
  };
  const moving = desk.moving(d.id);
  const sendWhy = canReceive ? null : d.state === "offline" ? `${d.name} is asleep: sending needs it awake` : desk.drop(d.id).message;
  const ringWhy = d.state !== "online" ? `${d.name} is asleep: ringing needs it awake` : null;

  return (
    <div
      className={`slot${shelf ? " slot--shelf" : ""}${hot ? " is-hot" : ""}`}
      role="listitem"
      data-slot={d.id}
      data-drop={d.self ? undefined : d.id}
      data-drop-pad="desk"
      style={{ left: sl.x, top: sl.y, width: sl.w, height: sl.h }}
      onPointerEnter={() => setHot(true)}
      onPointerLeave={() => setHot(false)}
      onFocus={(e) => (e.target as HTMLElement).matches(":focus-visible") && setHot(true)}
      onBlur={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setHot(false)}
    >
      <button className="slot-obj" type="button" data-open={d.id} aria-label={`${d.name}: ${stateWords(d, avail, unread.length, live)}. Open.`} style={{ width: sl.w, height: sl.h }} onClick={open} onKeyDown={onKey}>
        <Device device={d} k={sl.k} bodyRef={body} shadowRef={shadow} off={d.state === "offline" && !ctx.mode} face={<Face d={d} data={desk.face(d.id)} ctx={ctx} glass={measureGlass(d, sl.k)} />} />
      </button>
      <div className={`plate${shelf ? " plate--shelf" : ""}${sl.plateRow ? " plate--low" : ""}`} style={{ left: sl.w / 2, top: sl.h + (shelf ? 10 : 16) + sl.plateRow * 50, ["--pw" as string]: `${sl.pw}px` }}>
        <span className="nm">{d.name}</span>
        <span className="st">
          <StateLine d={d} avail={avail} live={live} short={shelf} />
        </span>
        {moving ? (
          <span className="prog" role="progressbar" aria-label={`Sending ${moving.name}`} aria-valuenow={Math.round(moving.progress * 100)} aria-valuemin={0} aria-valuemax={100}>
            <i style={{ transform: `scaleX(${moving.progress})` }} />
          </span>
        ) : null}
      </div>
      {!shelf && !d.self ? (
        <div className="quick" style={{ left: sl.w / 2, top: sl.h + 16 + 24 + sl.plateRow * 50 }}>
          {live?.popped ? (
            <button className="btn btn--sm" type="button" onClick={() => liveStore.bringForward(d.id)}>
              <Icon name="popout" size={16} />
              Bring forward
            </button>
          ) : avail.kind === "ready" && d.state !== "offline" ? (
            <button className="btn btn--sm" type="button" onClick={open}>
              <Icon name="screen" size={16} />
              Screen
            </button>
          ) : null}
          <button className="btn btn--sm" type="button" disabled={!canReceive} title={sendWhy ?? "Send a file"} onClick={() => void pickAndSend(d.id, d.name)}>
            <Icon name="upload" size={16} />
            Send
          </button>
          <button className={`btn btn--sm${ringing ? " btn--primary" : ""}`} type="button" disabled={!!ringWhy} title={ringWhy ?? (ringing ? `Stop ringing ${d.name}` : `Ring ${d.name}`)} onClick={() => void ring()}>
            <Icon name="bell" size={16} />
            {ringing ? "Stop" : "Ring"}
          </button>
        </div>
      ) : null}
    </div>
  );
}

function measureGlass(d: DeskDevice, k: number) {
  const g = measure(d, k);
  return { w: g.screen.w, h: g.screen.h };
}

function Footprint({ sl, big }: { sl: Slot<DeskDevice>; big: boolean }) {
  const { go } = useNav();
  return (
    <button className={`footprint${big ? " footprint--big" : ""}`} type="button" data-pair style={{ left: sl.x, top: sl.y, width: sl.w, height: sl.h }} aria-label="Add a device" onClick={() => go({ view: "pair" })}>
      <span className="pad" />
      <span className="plus">
        <Icon name="plus" size={20} stroke={2} />
      </span>
      <span className="lbl" style={sl.plateRow ? { top: "calc(100% + 64px)" } : undefined}>
        {big ? (
          <>
            Add a device<small>Your phone, tablet or another computer</small>
          </>
        ) : (
          "Add a device"
        )}
      </span>
    </button>
  );
}

/** Unread texts and notifications lying on the desk under their device's placard, with a notch pointing at it. */
function Slips({ d, list, place }: { d: DeskDevice; list: readonly DeskSlipItem[]; place: NonNullable<ReturnType<typeof slipPlace>> }) {
  const { go } = useNav();
  const n = list[0]!;
  const w = deskItemWords(n);
  const ref = useRef<HTMLDivElement>(null);
  const newest = useRef(n.key);
  // A new notification or text lands on top: from 28 px above, tilted 2 degrees, bouncy.
  useEffect(() => {
    if (newest.current === n.key) return;
    newest.current = n.key;
    const slip = ref.current?.querySelector<HTMLElement>(".dslip");
    if (!slip || reducedMotion()) return;
    const s = springEl(slip, { y: -28, opacity: 0, rotate: -2 }, { preset: "bouncy" });
    s.jump({ y: -28, opacity: 0, rotate: -2 });
    void s.to({ y: 0, opacity: 1, rotate: 0 });
  }, [n.key]);
  // A text opens its conversation; a notification the device's page.
  const open = () => (n.kind === "text" ? go({ view: "device", id: d.id, paper: "messages", thread: n.text.thread }) : go({ view: "device", id: d.id }));
  const more = list.length - 1;
  const label = `Newest on ${d.name}: ${w.app}, ${w.title}`;
  if (place.form === "chip")
    return (
      <div className="dstack dstack--chip" ref={ref} style={{ left: place.x, top: place.top }}>
        <button type="button" className="dslip" aria-label={`${d.name}: ${list.length} new. Open.`} onClick={open}>
          <SlipTile item={n} />
          <span className="cnt">{list.length} new</span>
        </button>
      </div>
    );
  if (place.form === "compact")
    return (
      <div className="dstack dstack--compact" ref={ref} style={{ left: place.x, top: place.top, width: place.width, ["--notch" as string]: `${place.notch}px` }}>
        <button type="button" className="dslip" aria-label={`${label}. Open ${d.name}.`} onClick={open}>
          <SlipTile item={n} />
          <div>
            <div className="tt">{w.title}</div>
            <div className="tx1">{w.text}</div>
          </div>
          {more > 0 ? <span className="more">+{more}</span> : null}
        </button>
      </div>
    );
  const canReply = n.kind === "text" || n.note.actions.some((a) => a.input);
  const reply = () => (n.kind === "text" ? go({ view: "device", id: d.id, paper: "messages", thread: n.text.thread, compose: true }) : go({ view: "device", id: d.id, reply: n.note.key }));
  return (
    <div className="dstack dstack--full" ref={ref} style={{ left: place.x, top: place.top, width: place.width, ["--notch" as string]: `${place.notch}px` }}>
      {list.length > 2 ? <span className="peek p2" aria-hidden="true" /> : null}
      {list.length > 1 ? <span className="peek p1" aria-hidden="true" /> : null}
      <article className="dslip" aria-label={label}>
        <SlipTile item={n} />
        <div>
          <div className="mt">
            <span>
              {w.app} · {formatClock(n.time)}
            </span>
            {more > 0 ? <span className="more">+{more} more</span> : null}
          </div>
          <div className="tt">{w.title}</div>
          {w.text ? <div className="tx">{w.text}</div> : null}
          <div className="acts">
            {canReply ? (
              <button className="btn btn--sm" type="button" onClick={reply}>
                <Icon name="reply" size={15} />
                Reply
              </button>
            ) : null}
            <button className="btn btn--sm btn--quiet" type="button" onClick={open}>
              Open {d.kind === "tablet" ? "tablet" : d.kind === "phone" ? "phone" : d.name}
            </button>
          </div>
        </div>
      </article>
    </div>
  );
}

/** Narrow windows: one device per shelf, its name and state to the right, the whole row one button. */
function Shelves({ desk, items, firstRun }: { desk: DeskData; items: DeskItem<DeskDevice>[]; firstRun?: boolean }) {
  const { go } = useNav();
  const views = useLiveViews();
  const drop = useDrop();
  const fxs = useFx();
  const now = useSecondTick(desk.devices.some((d) => !!desk.callFace(d.id, 0)));
  return (
    <>
      {items.map((it) => {
        if (it.add)
          return (
            <div className="shelfrow" role="listitem" key="add">
              <div className="obj">
                <span className="footprint" aria-hidden="true">
                  <span className="pad" />
                  <span className="plus">
                    <Icon name="plus" size={18} stroke={2} />
                  </span>
                </span>
              </div>
              <div className="info">
                <span className="nm">Add a device</span>
                <span className="st">Phone, tablet or computer</span>
              </div>
              <div className="board" />
              <button className="rowbtn" type="button" aria-label="Add a device" onClick={() => go({ view: "pair" })} />
            </div>
          );
        const d = it.device!;
        const live = views[d.id];
        const avail = desk.avail(d.id);
        const un = d.state === "online" && !firstRun ? slipItems(desk, d.id) : [];
        const k = fitK(d, 100, 100);
        const ctx = deskFaceCtx(d, desk, live, drop, fxs.sent[d.id], now);
        const moving = desk.moving(d.id);
        return (
          <div className={`shelfrow${drop.over === d.id ? " is-over" : ""}`} role="listitem" key={d.id} data-slot={d.id} data-drop={d.self ? undefined : d.id}>
            <div className="obj">
              <Device device={d} k={k} off={d.state === "offline" && !ctx.mode} face={<Face d={d} data={desk.face(d.id)} ctx={ctx} glass={measureGlass(d, k)} />} />
            </div>
            <div className="info">
              <span className="nm">{d.name}</span>
              <span className="st">
                <StateLine d={d} avail={avail} live={live} />
              </span>
              {un.length ? (
                <span className="un">
                  <SlipTile item={un[0]!} />
                  <span className="ut">
                    <b>{deskItemWords(un[0]!).title}:</b> {deskItemWords(un[0]!).text}
                  </span>
                  {un.length > 1 ? <em>+{un.length - 1}</em> : null}
                </span>
              ) : null}
              {moving ? (
                <span className="prog" role="progressbar" aria-label={`Sending ${moving.name}`} aria-valuenow={Math.round(moving.progress * 100)}>
                  <i style={{ transform: `scaleX(${moving.progress})` }} />
                </span>
              ) : null}
            </div>
            <div className="board" />
            <button className="rowbtn" type="button" data-open={d.id} aria-label={`${d.name}: ${stateWords(d, avail, un.length, live)}. Open.`} onClick={() => go({ view: "device", id: d.id === SELF_ID ? SELF_ID : d.id })} />
          </div>
        );
      })}
    </>
  );
}
