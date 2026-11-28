/**
 * The Overview's Calls card (spec/phase3.md 1.3): only with missed calls not yet seen (opening the Calls paper
 * sees them). The newest missed call, with Text and Call back (disabled with the reason while the phone is asleep).
 */
import { useNav } from "../../../app/nav";
import { callerName, isDialable } from "../../../lib/calls";
import { formatClock } from "../../../lib/format";
import { missedSince } from "../../../lib/papers";
import { useNow } from "../../../lib/useNow";
import { initialsOf, type DeskDevice } from "../../../tabletop/deskDevice";
import { useHub } from "../../../state/hub";
import { Btn, IBtn } from "../../../ui/controls";
import { Icon } from "../../../ui/icons";
import { openPaper } from "../DevicePage";
import { Avatar } from "../papers/avatar";
import { useDial, useTextNumber } from "../papers/CallsPaper";

export function CallsCard({ d }: { d: DeskDevice }) {
  const { go } = useNav();
  const history = useHub((s) => s.callHistory[d.id]);
  const seenAt = useHub((s) => s.callsSeenAt[d.id]);
  const now = useNow(60_000);
  const text = useTextNumber(d);
  const dial = useDial(d);
  const missed = missedSince(history, seenAt ?? now - 86_400_000);
  const c = missed[0];
  if (!c) return null;
  const who = callerName(c.contact_name, c.number);
  const off = d.state !== "online";
  const dialable = isDialable(c.number);
  return (
    <section className="card" aria-labelledby="c-calls">
      <div className="card-h">
        <h2 id="c-calls">Calls</h2>
        <span className="meta">{missed.length} missed</span>
        <button className="lnk" type="button" onClick={() => openPaper(go, d.id, "calls")}>
          <Icon name="call" size={16} />
          All calls
        </button>
      </div>
      <div className="ovcall">
        <Avatar initials={initialsOf(c.contact_name)} />
        <span className="ovt">
          <b>{who}</b>
          <span className="missed">
            <Icon name="missed" size={15} />
            Missed · <span className="tnum">{formatClock(c.time)}</span>
          </span>
        </span>
        {dialable ? (
          <span className="ovacts">
            {text ? <IBtn icon="msg" label={`Text ${who}`} size={18} onClick={() => text(c.number)} /> : null}
            <Btn size="sm" icon="call" disabled={off} why={off ? `${d.name} is asleep: calling needs it awake` : null} onClick={() => void dial(c.number ?? "", c.sim)}>
              Call back
            </Btn>
          </span>
        ) : null}
      </div>
    </section>
  );
}
