/**
 * A text arriving while AxiHub is in front (spec/phase3.md 2.7): an AxiHub toast with the person, two lines of
 * the text, Reply and Open. Reply turns the actions into a field and a send button in place; once the phone has
 * it, the toast says what was sent and leaves. Only texts the core presents (`sms_changed.present`: new, live,
 * unread, at most an hour old, and "Show texts here" on); none for the conversation already on screen. While
 * AxiHub is hidden or not focused the shell shows a Windows notification with a reply box instead.
 *
 * The toasts live in the same corner as the others (the `.toasts` region of src/ui/Toasts.tsx).
 */
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { errorMessage, type SmsMessage } from "../api/contract";
import { useNav } from "../app/nav";
import { formatClock } from "../lib/format";
import { initials, oneLine } from "../lib/messages";
import { springEl } from "../motion/spring";
import { useHub, useHubContext } from "../state/hub";
import { Icon } from "../ui/icons";
import { openPaper } from "./device/DevicePage";
import { Avatar } from "./device/papers/avatar";
import { shownConversation } from "./device/papers/MessagesPaper";

const TIMEOUT = 8000;

export function MessageToasts() {
  const { store } = useHubContext();
  const [list, setList] = useState<SmsMessage[]>([]);
  const [region, setRegion] = useState<HTMLElement | null>(null);
  useEffect(() => {
    const find = () => setRegion(document.querySelector<HTMLElement>(".toasts"));
    find();
    const t = window.setTimeout(find, 100);
    return () => window.clearTimeout(t);
  }, []);
  useEffect(
    () =>
      store.onSms((e) => {
        if (!e.present || !document.hasFocus()) return;
        const shown = shownConversation;
        if (shown && shown.source === e.item.source && shown.thread === e.item.thread) return;
        // One toast per conversation: a newer text replaces it.
        setList((l) => [...l.filter((m) => !(m.source === e.item.source && m.thread === e.item.thread)), e.item].slice(-3));
      }),
    [store],
  );
  const remove = useCallback((id: string) => setList((l) => l.filter((m) => m.id !== id)), []);
  if (!region) return null;
  return createPortal(
    <>
      {list.map((m) => (
        <MessageToast key={m.id} m={m} onGone={() => remove(m.id)} />
      ))}
    </>,
    region,
  );
}

/** One text, as a toast. Exported for the review states, which can open its reply field. */
export function MessageToast({ m, onGone, replyText }: { m: SmsMessage; onGone: () => void; replyText?: string }) {
  const { api } = useHubContext();
  const { go } = useNav();
  const phone = useHub((s) => s.paired.find((p) => p.id === m.source)?.name ?? "your phone");
  const el = useRef<HTMLDivElement>(null);
  const timer = useRef(0);
  const [leaving, setLeaving] = useState(false);
  const [mode, setMode] = useState<"acts" | "reply" | "sent">(replyText !== undefined ? "reply" : "acts");
  const [text, setText] = useState(replyText ?? "");
  const [sent, setSent] = useState("");
  const [err, setErr] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const who = m.contact_name?.trim() || m.address;

  const close = useCallback(() => setLeaving(true), []);
  const arm = useCallback(
    (ms = TIMEOUT) => {
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(close, ms);
    },
    [close],
  );
  useLayoutEffect(() => {
    const e = el.current;
    if (!e) return;
    void springEl(e, { y: 24, opacity: 0, scale: 0.98 }, { preset: "bouncy" }).to({ y: 0, opacity: 1, scale: 1 });
  }, []);
  useEffect(() => {
    if (mode === "acts") arm();
    else if (mode === "sent") arm(2200);
    else window.clearTimeout(timer.current);
    return () => window.clearTimeout(timer.current);
  }, [mode, arm]);
  useEffect(() => {
    if (mode === "reply") field.current?.focus();
  }, [mode]);
  useEffect(() => {
    if (!leaving) return;
    const e = el.current;
    window.clearTimeout(timer.current);
    if (!e) return onGone();
    void springEl(e, {}, { preset: "snappy" })
      .to({ opacity: 0, y: 8 }, { preset: "snappy" })
      .then(onGone);
  }, [leaving, onGone]);

  const send = async () => {
    const v = text.trim();
    if (!v) return;
    setErr(null);
    try {
      await api.send_sms(m.source, m.address, v, m.sim);
      setSent(v);
      setMode("sent");
    } catch (e) {
      setErr(errorMessage(e));
    }
  };

  return (
    <div
      ref={el}
      className="toast toast--msg"
      role="status"
      onMouseEnter={() => window.clearTimeout(timer.current)}
      onMouseLeave={() => {
        if (mode === "acts") arm();
        else if (mode === "sent") arm(2200);
      }}
    >
      <Avatar initials={initials(m.contact_name)} className="av--toast" />
      <div className="tx">
        <span className="tm tnum">
          Message · {phone} · {formatClock(m.time)}
        </span>
        <b>{who}</b>
        <span className="tbody">{oneLine(m.body) || (m.kind === "mms" ? "Picture message" : "")}</span>
        {mode === "acts" ? (
          <div className="tacts">
            <button className="btn btn--sm btn--sunk" type="button" onClick={() => setMode("reply")}>
              <Icon name="reply" size={15} />
              Reply
            </button>
            <button
              className="btn btn--sm btn--quiet"
              type="button"
              onClick={() => {
                close();
                openPaper(go, m.source, "messages", { thread: m.thread });
              }}
            >
              Open
            </button>
          </div>
        ) : mode === "reply" ? (
          <form
            className="reply treply"
            onSubmit={(e) => {
              e.preventDefault();
              void send();
            }}
          >
            <input
              ref={field}
              className="field"
              aria-label={`Reply to ${who}`}
              placeholder={`Reply to ${who}`}
              autoComplete="off"
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  setMode("acts");
                }
              }}
            />
            <button className="btn btn--primary btn--sm" type="submit" aria-label="Send" title="Send (Enter)">
              <Icon name="send" size={15} />
            </button>
          </form>
        ) : (
          <p className="note-ack" role="status">
            <Icon name="check" size={15} />
            Sent from {phone}: “{sent}”
          </p>
        )}
        {err ? (
          <p className="fielderr" role="alert">
            {err}
          </p>
        ) : null}
      </div>
      <button type="button" className="ibtn" aria-label="Close" onClick={close}>
        <Icon name="x" size={18} />
      </button>
    </div>
  );
}
