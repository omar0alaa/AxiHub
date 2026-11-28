/**
 * The Overview's Messages card (spec/phase3.md 1.3): only while the phone has unread conversations. One row per
 * unread conversation (the newest incoming text and its time); a row opens it on the Messages paper.
 */
import { useNav } from "../../../app/nav";
import { formatClock } from "../../../lib/format";
import { initials, oneLine, threadName } from "../../../lib/messages";
import { useHub } from "../../../state/hub";
import type { DeskDevice } from "../../../tabletop/deskDevice";
import { Icon } from "../../../ui/icons";
import { openPaper } from "../DevicePage";
import { Avatar } from "../papers/avatar";

export function MessagesCard({ d }: { d: DeskDevice }) {
  const { go } = useNav();
  const threads = useHub((s) => s.smsThreads[d.id]);
  const unread = (threads ?? []).filter((t) => t.unread > 0);
  if (!unread.length) return null;
  const total = unread.reduce((n, t) => n + t.unread, 0);
  return (
    <section className="card" aria-labelledby="c-sms">
      <div className="card-h">
        <h2 id="c-sms">Messages</h2>
        <span className="meta">{total} unread</span>
        <button className="lnk" type="button" onClick={() => openPaper(go, d.id, "messages")}>
          <Icon name="msg" size={16} />
          All messages
        </button>
      </div>
      <div className="ovrows">
        {unread.map((t) => (
          <button key={t.thread} className="ovrow" type="button" onClick={() => openPaper(go, d.id, "messages", { thread: t.thread })}>
            <Avatar initials={initials(t.contact_name)} />
            <span className="ovt">
              <b>{threadName(t)}</b>
              <span>{(t.last.direction === "outgoing" ? "You: " : "") + oneLine(t.last.body)}</span>
            </span>
            <time className="tnum">{formatClock(t.last.time)}</time>
          </button>
        ))}
      </div>
    </section>
  );
}
