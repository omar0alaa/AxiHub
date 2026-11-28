/** Small pieces shared by the views: placard state lines, the words for screen readers, file icons. */
import type { ReactNode } from "react";
import type { NotificationItem } from "../api/contract";
import { appTile } from "../tabletop/apps";
import { sinceWords, type DeskDevice } from "../tabletop/deskDevice";
import type { ScreenAvail } from "../tabletop/useDesk";
import { Icon } from "../ui/icons";
import type { LiveView } from "../live/liveStore";

/** The state line under a device's name on its placard (DESIGN.md 6.3). */
export function StateLine({ d, avail, live, short, unread }: { d: DeskDevice; avail?: ScreenAvail; live?: LiveView; short?: boolean; unread?: number }) {
  void unread;
  if (d.self) return <span>{d.kind === "laptop" ? "This laptop" : "This PC"}</span>;
  if (d.state === "offline") {
    const since = sinceWords(d.lastSeen);
    return (
      <>
        <Icon name="moon" size={15} />
        <span>{since ? `Asleep since ${since}` : "Asleep"}</span>
      </>
    );
  }
  if (d.state === "connecting")
    return (
      <>
        <span className="dotoff" aria-hidden="true" />
        <span>Connecting</span>
      </>
    );
  const b = d.battery;
  const parts: ReactNode[] = [];
  if (b) {
    parts.push(
      <span key="b" className={`tnum${b.level <= 15 && !b.charging ? " low" : ""}`}>
        {b.level}%
      </span>,
    );
    if (b.charging) parts.push(<Icon key="c" name="bolt" size={14} />);
  }
  if (d.path === "relay") parts.push(<span key="r">{parts.length ? "· " : ""}via relay</span>);
  if (!short && live?.popped)
    parts.push(
      <span key="s" className="scr">
        {parts.length ? <span className="sep">· </span> : null}
        <Icon name="popout" size={15} />
        Own window
      </span>,
    );
  else if (!short && avail?.kind === "ready")
    parts.push(
      <span key="s" className="scr">
        {parts.length ? <span className="sep">· </span> : null}
        <Icon name="screen" size={15} />
        Screen
      </span>,
    );
  if (!parts.length) parts.push(<span key="o">Awake</span>);
  return (
    <>
      <span className="dotlive" aria-hidden="true" />
      {parts}
    </>
  );
}

/** "Pixel phone: 64% battery, connected on Wi-Fi, 3 new notifications, screen ready." */
export function stateWords(d: DeskDevice, avail: ScreenAvail | undefined, unread: number, live?: LiveView): string {
  if (d.self) return "this PC";
  if (d.state === "offline") {
    const since = sinceWords(d.lastSeen);
    return since ? `asleep since ${since}` : "asleep";
  }
  if (d.state === "connecting") return "connecting";
  const parts: string[] = [];
  if (d.battery) parts.push(`${d.battery.level}% battery${d.battery.charging ? ", charging" : ""}`);
  parts.push(d.path === "relay" ? `connected through the relay${d.rtt !== null ? `, ${Math.round(d.rtt)} ms` : ""}` : `connected${d.network ? ` on ${d.network}` : ""}`);
  if (unread) parts.push(`${unread} new notification${unread > 1 ? "s" : ""}`);
  if (live?.popped) parts.push("its screen is in its own window");
  else if (avail?.kind === "ready") parts.push("screen ready");
  return parts.join(", ");
}

export function AppTileBox({ item, icon, className = "app" }: { item: Pick<NotificationItem, "app_id" | "app_name">; icon?: string | null; className?: string }) {
  const t = appTile(item.app_id, item.app_name);
  return (
    <span className={className} style={{ background: t.bg, color: t.fg }} aria-hidden="true">
      {icon ? <img src={icon} alt="" /> : t.mono}
    </span>
  );
}

export type FileKind = "image" | "pdf" | "video" | "doc" | "sheet" | "zip" | "folder" | "file";

export function fileKind(name: string): FileKind {
  const n = name.toLowerCase();
  if (/\.(jpe?g|png|heic|heif|webp|gif|bmp|avif)$/.test(n)) return "image";
  if (/\.pdf$/.test(n)) return "pdf";
  if (/\.(mp4|mov|mkv|webm|avi|m4v)$/.test(n)) return "video";
  if (/\.(docx?|odt|rtf|txt|md|pages)$/.test(n)) return "doc";
  if (/\.(xlsx?|ods|csv|numbers)$/.test(n)) return "sheet";
  if (/\.(zip|7z|rar|tar|gz|tgz)$/.test(n)) return "zip";
  if (!/\.[a-z0-9]{1,6}$/.test(n)) return "folder";
  return "file";
}

export function FileIcon({ name }: { name: string }) {
  return <span className={`ficon ${fileKind(name)}`} aria-hidden="true" />;
}

/** Plain text with the matches of a search highlighted. */
export function Highlight({ text, q }: { text: string; q: string }) {
  const query = q.trim();
  if (!query) return <>{text}</>;
  const lower = text.toLowerCase();
  const ql = query.toLowerCase();
  const out: ReactNode[] = [];
  let i = 0;
  let k = 0;
  for (;;) {
    const at = lower.indexOf(ql, i);
    if (at < 0) break;
    if (at > i) out.push(text.slice(i, at));
    out.push(<mark key={k++}>{text.slice(at, at + query.length)}</mark>);
    i = at + query.length;
  }
  out.push(text.slice(i));
  return <>{out}</>;
}

/** "a kind word" for a device: phone, tablet, laptop, computer. */
export function kindNoun(kind: DeskDevice["kind"]): string {
  return kind === "phone" ? "phone" : kind === "tablet" ? "tablet" : kind === "laptop" ? "laptop" : "computer";
}
