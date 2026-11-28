/**
 * The face (DESIGN.md section 4): what a device's glass shows whenever there is no live picture of it. Dark
 * glass like an always-on display, carrying only data AxiHub really has. It never shows a clock, a
 * wallpaper or app icons in a grid: nothing that could be mistaken for the device's own screen.
 *
 * Faces are aria-hidden; their content is in the device object's label.
 */
import type { ReactNode } from "react";
import type { NotificationItem } from "../api/contract";
import { Icon } from "../ui/icons";
import { appTile } from "./apps";
import { sinceWords, type DeskDevice, type FaceData } from "./deskDevice";
import { density } from "./models";

export type FaceMode =
  | "idle"
  | "connecting"
  | "asleep"
  | "drop"
  | "refuse"
  | "receiving"
  | "sent"
  | "ringing"
  | "starting"
  | "lost"
  | "popped"
  | "problem"
  | "call"
  | "incall"
  | "consent";

export interface FaceCtx {
  mode?: FaceMode;
  /** drop: the pointer is over it */
  over?: boolean;
  /** refuse, lost, problem: why */
  reason?: string;
  /** receiving: 0..1 */
  progress?: number;
  file?: string;
  /** problem: the headline ("Not connected") */
  title?: string;
  /** call, incall: who */
  who?: string;
  /** incall: the duration ("3:07"), or empty while dialling */
  dur?: string;
}

export function faceModeOf(d: DeskDevice, ctx: FaceCtx): FaceMode {
  if (ctx.mode) return ctx.mode;
  return d.state === "offline" ? "asleep" : d.state === "connecting" ? "connecting" : "idle";
}

export function AppTileView({ item, className = "ft-app", icon }: { item: Pick<NotificationItem, "app_id" | "app_name">; className?: string; icon?: string | null }) {
  const t = appTile(item.app_id, item.app_name);
  return (
    <span className={className} style={{ background: t.bg, color: t.fg }} aria-hidden="true">
      {icon ? <img src={icon} alt="" /> : t.mono}
    </span>
  );
}

function Battery({ d, big }: { d: DeskDevice; big?: boolean }) {
  if (!d.battery) return null;
  const b = d.battery;
  return (
    <span className={`ft-batt${b.level <= 15 && !b.charging ? " low" : ""}`}>
      <b>{b.level}</b>
      <i>%</i>
      {b.charging ? <Icon name="bolt" size={big ? "0.62em" : "0.7em"} stroke={2} /> : null}
    </span>
  );
}

function LinkLine({ d }: { d: DeskDevice }) {
  if (d.self) return <>This PC</>;
  if (d.path === "relay")
    return (
      <>
        <Icon name="relay" size="1.05em" stroke={2} />
        Via relay{d.rtt !== null ? ` · ${Math.round(d.rtt)} ms` : ""}
      </>
    );
  if (d.network)
    return (
      <>
        <Icon name="wifi" size="1.05em" stroke={2} />
        {d.network}
      </>
    );
  return null;
}

/** What plays: one quiet line (the title, then the artist), never the artwork. */
function MediaLine({ data }: { data: FaceData }) {
  const m = data.media;
  if (!m) return null;
  return (
    <span className="ft-media">
      <Icon name={m.playing ? "note" : "pause"} size="1.05em" stroke={2} />
      <span>
        {m.playing ? "" : "Paused · "}
        {m.title}
        {m.artist ? <i> · {m.artist}</i> : null}
      </span>
    </span>
  );
}

/** A text is a person, not an app: a round initials avatar where a notification has its app's tile. */
function TextAvatar({ initials }: { initials: string }) {
  return (
    <span className="ft-app ft-av" aria-hidden="true">
      {initials || <Icon name="person" size="0.95em" stroke={2.2} />}
    </span>
  );
}

function Clip({ data }: { data: FaceData }) {
  const c = data.clip;
  if (!c) return null;
  return (
    <span className="ft-clip">
      <Icon name={c.kind === "image" ? "image" : c.kind === "link" ? "link" : "copy"} size="1.1em" stroke={2} />
      <span>{c.short}</span>
    </span>
  );
}

export function Face({ d, data, ctx, glass }: { d: DeskDevice; data: FaceData; ctx: FaceCtx; glass: { w: number; h: number } }) {
  const mode = faceModeOf(d, ctx);
  const { d: den, portrait } = density(glass.w, glass.h);
  const big = den === "m" || den === "l";
  const cls = `face face--${den} ${portrait ? "face--port" : "face--land"} face--${mode}${d.self ? " face--self" : ""}${ctx.over ? " is-over" : ""}`;
  // Large screens scale the face's type with the glass, so a laptop's face is not a postage stamp.
  const style = den === "l" ? { fontSize: `${Math.max(15, Math.min(24, portrait ? glass.w / 20 : glass.h / 17))}px` } : undefined;
  const key = `${mode}-${den}`;
  const wrap = (children: ReactNode) => (
    <div className={cls} style={style} key={key}>
      {children}
    </div>
  );
  const center = (children: ReactNode) => wrap(<div className="ft-center">{children}</div>);

  if (mode === "asleep") {
    const since = sinceWords(d.lastSeen);
    return center(
      <>
        <Icon name="moon" size="1.5em" stroke={2} />
        <span className="ft-word">Asleep</span>
        {den !== "xs" && since ? <span className="ft-sub">since {since}</span> : null}
        {big && d.battery ? <span className="ft-sub">{d.battery.level}% when last seen</span> : null}
      </>,
    );
  }
  if (mode === "drop" || mode === "refuse") {
    const refuse = mode === "refuse";
    return center(
      <>
        <Icon name={refuse ? "block" : "down"} size="1.7em" stroke={2} />
        <span className="ft-word">{refuse ? (ctx.reason ?? "Can’t receive") : ctx.over ? "Release to send" : "Drop to send"}</span>
      </>,
    );
  }
  if (mode === "receiving") {
    const p = Math.max(0, Math.min(1, ctx.progress ?? 0));
    return center(
      <>
        <span className="ft-pct">
          <b>{Math.round(p * 100)}</b>
          <i>%</i>
        </span>
        {den !== "xs" ? <span className="ft-sub ft-file">{ctx.file ?? ""}</span> : null}
        <span className="ft-bar">
          <i style={{ transform: `scaleX(${p.toFixed(3)})` }} />
        </span>
      </>,
    );
  }
  if (mode === "sent") {
    return center(
      <>
        <Icon name="check" size="1.8em" stroke={2} />
        <span className="ft-word">{d.self ? "Received" : "Sent"}</span>
        {den !== "xs" ? <span className="ft-sub ft-file">{ctx.file ?? ""}</span> : null}
      </>,
    );
  }
  if (mode === "popped") {
    // Its screen is open in its own window: the face never shows the stream a second time.
    return center(
      <>
        <Icon name="popout" size="1.7em" stroke={2} />
        <span className="ft-word">In its own window</span>
      </>,
    );
  }
  if (mode === "ringing") {
    return center(
      <>
        <Icon name="bell" size="2em" stroke={2} />
        <span className="ft-word">Ringing</span>
        {big ? <span className="ft-sub">Loud, even on silent</span> : null}
      </>,
    );
  }
  // Phase 3: a call ringing on the phone, a call in progress, a screen request waiting for Allow on the device.
  if (mode === "call") {
    return center(
      <>
        <Icon name="call" size="1.9em" stroke={2} />
        <span className="ft-word">{den === "xs" ? "Call" : "Incoming call"}</span>
        {big ? <span className="ft-sub ft-file">{ctx.who ?? ""}</span> : null}
      </>,
    );
  }
  if (mode === "incall") {
    return center(
      <>
        <Icon name="call" size="1.6em" stroke={2} />
        <span className="ft-word tnum">{ctx.dur || "Calling"}</span>
        {big ? <span className="ft-sub ft-file">{ctx.who ?? "On a call"}</span> : null}
      </>,
    );
  }
  if (mode === "consent") {
    return center(
      <>
        <Icon name="screencheck" size="1.9em" stroke={2} />
        <span className="ft-word">Waiting for Allow</span>
        {big ? <span className="ft-sub">Choose Entire screen, then Start</span> : null}
      </>,
    );
  }
  if (mode === "problem") {
    return center(
      <>
        <Icon name="warn" size="1.7em" stroke={2} />
        <span className="ft-word">{ctx.title ?? "Not connected"}</span>
        {den !== "xs" && ctx.reason ? <span className="ft-sub">{ctx.reason}</span> : null}
      </>,
    );
  }

  // idle, connecting, starting, lost: the glance.
  const status =
    mode === "connecting" ? (
      <span className="ft-status">Connecting</span>
    ) : mode === "starting" ? (
      <>
        <span className="ft-status">Starting the screen</span>
        <span className="ft-bar ft-bar--indet">
          <i />
        </span>
      </>
    ) : mode === "lost" ? (
      <span className="ft-status">{ctx.reason ?? "Screen stopped"}</span>
    ) : null;

  if (d.self) {
    return center(
      <>
        <Icon name="hub" size="1.8em" stroke={2} />
        <span className="ft-word">{d.kind === "laptop" || d.kind === "desktop" ? "This PC" : "This device"}</span>
        {big ? <Clip data={data} /> : null}
      </>,
    );
  }
  // A computer seen from another device has no battery: its glance is that it is awake, and its clipboard.
  if (!d.battery) {
    const word = mode === "connecting" ? "Connecting" : "Awake";
    if (!big) {
      return center(
        <>
          <Icon name="hub" size="1.5em" stroke={2} />
          <span className="ft-word">{word}</span>
        </>,
      );
    }
    return center(
      <>
        <Icon name="hub" size="1.8em" stroke={2} />
        <span className="ft-word">{word}</span>
        <span className="ft-sub">
          <LinkLine d={d} />
        </span>
        <MediaLine data={data} />
        <Clip data={data} />
        {mode === "starting" || mode === "lost" ? status : null}
      </>,
    );
  }

  // Unread texts first (round avatars), then notifications (app tiles); they count together.
  type Row = { key: string; tile: ReactNode; title: string; text: string };
  const un: Row[] = [
    ...data.texts.map((t) => ({ key: `t:${t.thread}`, tile: <TextAvatar initials={t.initials} />, title: t.who, text: t.text })),
    ...data.unread.map((n) => ({ key: n.key, tile: <AppTileView item={n} />, title: n.title || n.app_name, text: n.text })),
  ];
  const count = un.length;
  const stack =
    count > 0 ? (
      <span className="ft-stack">
        {un.slice(0, 3).map((n) => (
          <span key={n.key} style={{ display: "contents" }}>
            {n.tile}
          </span>
        ))}
        <em>{count}</em>
      </span>
    ) : null;
  const top = (
    <span className="ft-top">
      <LinkLine d={d} />
    </span>
  );

  if (den === "xs")
    return center(
      <>
        <Battery d={d} />
        {count ? <span className="ft-dot">{count}</span> : null}
      </>,
    );
  if (den === "s")
    return center(
      <>
        <Battery d={d} />
        {stack}
        {status}
      </>,
    );
  const rows = den === "l" ? un.slice(0, 3) : un.slice(0, 1);
  const list = rows.map((n) => (
    <span className="ft-note" key={n.key}>
      {n.tile}
      <span>
        <b>{n.title}</b>
        {den === "l" && n.text ? <i>{n.text}</i> : null}
      </span>
    </span>
  ));
  if (portrait) {
    return wrap(
      <>
        {top}
        <div className="ft-main">
          <Battery d={d} big />
          {count ? <span className="ft-count">{count} new</span> : null}
        </div>
        <div className="ft-list">{list}</div>
        <MediaLine data={data} />
        <Clip data={data} />
        {status}
      </>,
    );
  }
  return wrap(
    <>
      <div className="ft-colA">
        {top}
        <Battery d={d} big />
        {d.battery.charging ? <span className="ft-sub">Charging</span> : null}
        {status}
      </div>
      <div className="ft-colB">
        {count ? <span className="ft-count">{count} new</span> : null}
        {list}
        <MediaLine data={data} />
        {den === "l" ? <Clip data={data} /> : null}
      </div>
    </>,
  );
}
