/**
 * A notification as a slip (DESIGN.md 8): the app tile, app and time, title, text; Reply when the notification
 * offers it (an inline field and Send in place of the actions; afterwards "Replied: ..." with a check), Copy
 * code for a one-time code, its other actions, and a dismiss button ("Dismiss everywhere"). Dismissed slips
 * slide 40 px right and fade (snappy); the ones below close the gap (FLIP); new ones drop in from -14 px.
 */
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent, type RefObject } from "react";
import { errorMessage, type NotificationItem } from "../../api/contract";
import { formatClock } from "../../lib/format";
import { plainActions, replyAction } from "../../lib/notifications";
import { reducedMotion, springEl } from "../../motion/spring";
import { useApi, useHubContext } from "../../state/hub";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { AppTileBox, Highlight } from "../common";

const iconCache = new Map<string, string | null>();

/** The notification's icon as a URL, when the core has fetched it. */
export function useNotificationIcon(hash: string | null): string | null {
  const api = useApi();
  const [loaded, setLoaded] = useState<{ hash: string; url: string | null } | null>(null);
  useEffect(() => {
    if (!hash || iconCache.has(hash)) return;
    let off = false;
    void api
      .notification_icon_url(hash)
      .then((u) => {
        if (u) iconCache.set(hash, u);
        if (!off) setLoaded({ hash, url: u });
      })
      .catch(() => {});
    return () => {
      off = true;
    };
  }, [api, hash]);
  if (!hash) return null;
  return iconCache.get(hash) ?? (loaded?.hash === hash ? loaded.url : null);
}
/** A one-time code in the text ("482 913", "4829"), for Copy code. */
export function oneTimeCode(item: Pick<NotificationItem, "title" | "text">): string | null {
  const text = `${item.title} ${item.text}`;
  if (!/\b(code|otp|pin|verification|passcode)\b/i.test(text)) return null;
  const m = /\b(\d{3}[ -]?\d{3}|\d{4,8})\b/.exec(item.text);
  return m ? m[1]!.replace(/[ -]/g, "") : null;
}

export function NoteSlip({ item, deviceName, awake, query = "", autoReply, history }: { item: NotificationItem; deviceName: string; awake: boolean; query?: string; autoReply?: boolean; history?: boolean }) {
  const { api } = useHubContext();
  const toast = useToast();
  const icon = useNotificationIcon(item.icon);
  const el = useRef<HTMLElement>(null);
  const [replying, setReplying] = useState(() => !!autoReply && item.actions.some((a) => a.input) && awake);
  const [text, setText] = useState("");
  const [sending, setSending] = useState(false);
  const [replied, setReplied] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const reply = replyAction(item);
  const actions = plainActions(item);
  const code = oneTimeCode(item);
  const active = item.state === "active";

  const send = async (e: FormEvent) => {
    e.preventDefault();
    const v = text.trim();
    if (!v || !reply) return;
    setSending(true);
    setErr(null);
    try {
      await api.notification_action(item.source, item.key, reply.id, v);
      setReplied(v);
      setReplying(false);
      toast({ icon: "reply", title: `Sent through ${item.app_name} on ${deviceName}`, text: `To ${item.title}: ${v}`, timeout: 3500 });
    } catch (e2) {
      setErr(errorMessage(e2));
    } finally {
      setSending(false);
    }
  };
  const act = async (id: string, label: string) => {
    setErr(null);
    try {
      await api.notification_action(item.source, item.key, id, null);
      setDone(label);
    } catch (e2) {
      setErr(errorMessage(e2));
    }
  };
  const dismiss = async () => {
    const node = el.current;
    if (node && !reducedMotion()) await springEl(node, { x: 0, opacity: 1 }, { preset: "snappy" }).to({ x: 40, opacity: 0 });
    try {
      await api.notification_dismiss(item.source, item.key);
    } catch (e2) {
      if (node) springEl(node, {}, { preset: "snappy" }).jump({ x: 0, opacity: 1 });
      toast({ bad: true, icon: "warn", title: "Couldn’t dismiss it", text: errorMessage(e2) });
    }
  };
  const copy = async () => {
    if (!code) return;
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
    } catch {
      toast({ bad: true, icon: "warn", title: "Couldn’t copy the code" });
    }
  };

  return (
    <article className={`note${history && active ? " is-active" : ""}`} data-key={item.key} ref={el} aria-label={`${item.app_name}: ${item.title}`}>
      <AppTileBox item={item} icon={icon} />
      <div style={{ minWidth: 0 }}>
        <div className="mt">
          <span>{item.app_name}</span>
          {history ? null : (
            <>
              <span aria-hidden="true">·</span>
              <time className="tnum">{formatClock(item.time)}</time>
            </>
          )}
        </div>
        {item.title ? (
          <div className="tt">
            <Highlight text={item.title} q={query} />
          </div>
        ) : null}
        {item.text ? (
          <div className="tx">
            <Highlight text={item.text} q={query} />
          </div>
        ) : null}
        {history && active ? <span className="still">Still on the device</span> : null}
        {history || !active ? null : replied ? (
          <p className="note-ack">
            <Icon name="check" size={16} />
            Replied: “{replied}”
          </p>
        ) : done ? (
          <p className="note-ack">
            <Icon name="check" size={16} />
            {done}: sent to {deviceName}
          </p>
        ) : replying && reply ? (
          <ReplyForm label={`Reply to ${item.title || item.app_name}`} value={text} onChange={setText} onSubmit={send} onCancel={() => setReplying(false)} busy={sending} />
        ) : reply || actions.length || code ? (
          <div className="acts">
            {reply ? (
              <button className="btn" type="button" disabled={!awake} title={awake ? undefined : `Replying needs ${deviceName} awake`} onClick={() => setReplying(true)}>
                <Icon name="reply" size={16} />
                {reply.label && reply.label.toLowerCase() !== "reply" ? reply.label : "Reply"}
              </button>
            ) : null}
            {code ? (
              <button className="btn" type="button" onClick={() => void copy()}>
                <Icon name={copied ? "check" : "copy"} size={16} />
                {copied ? "Copied" : "Copy code"}
              </button>
            ) : null}
            {actions.map((a) => (
              <button key={a.id} className="btn" type="button" disabled={!awake} title={awake ? undefined : `Needs ${deviceName} awake`} onClick={() => void act(a.id, a.label)}>
                {a.label}
              </button>
            ))}
          </div>
        ) : null}
        {err ? (
          <p className="note-err" role="alert">
            {err}
          </p>
        ) : null}
      </div>
      {history ? (
        <time className="tnum">{formatClock(item.time)}</time>
      ) : (
        <button className="ibtn x" type="button" aria-label={`Dismiss everywhere: ${item.title || item.app_name}`} title="Dismiss everywhere" onClick={() => void dismiss()}>
          <Icon name="x" size={16} />
        </button>
      )}
    </article>
  );
}

function ReplyForm({ label, value, onChange, onSubmit, onCancel, busy }: { label: string; value: string; onChange: (v: string) => void; onSubmit: (e: FormEvent) => void; onCancel: () => void; busy: boolean }) {
  const form = useRef<HTMLFormElement>(null);
  const input = useRef<HTMLInputElement>(null);
  useLayoutEffect(() => {
    input.current?.focus({ preventScroll: false });
    if (form.current && !reducedMotion()) {
      const s = springEl(form.current, { y: -6, opacity: 0 }, { preset: "smooth" });
      s.jump({ y: -6, opacity: 0 });
      void s.to({ y: 0, opacity: 1 });
    }
  }, []);
  return (
    <form className="reply" ref={form} onSubmit={onSubmit}>
      <input
        ref={input}
        className="field"
        aria-label={label}
        placeholder={label}
        autoComplete="off"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            e.preventDefault();
            onCancel();
          }
        }}
      />
      <button className="btn btn--primary" type="submit" disabled={busy || !value.trim()}>
        {busy ? <span className="spin" aria-hidden="true" /> : <Icon name="send" size={16} />}
        Send
      </button>
    </form>
  );
}

/**
 * FLIP for a list whose items come and go: items that stay move from where they were; new ones drop in from
 * -14 px with the bouncy spring.
 */
export function useFlipList(container: RefObject<HTMLElement | null>, keys: readonly string[]) {
  // Layout positions (offsetTop is not affected by transforms), so a flip in progress does not skew the next.
  const tops = useRef(new Map<string, number>());
  const known = useRef<Set<string> | null>(null);
  const sig = keys.join("|");
  useLayoutEffect(() => {
    const c = container.current;
    if (!c) return;
    const items = [...c.querySelectorAll<HTMLElement>(":scope > [data-key]")];
    const prevKnown = known.current;
    if (!reducedMotion()) {
      for (const el of items) {
        const k = el.dataset.key!;
        const before = tops.current.get(k);
        if (prevKnown && !prevKnown.has(k)) {
          const s = springEl(el, { y: -14, opacity: 0, scale: 0.98 }, { preset: "bouncy" });
          s.jump({ y: -14, opacity: 0, scale: 0.98 });
          void s.to({ y: 0, opacity: 1, scale: 1 });
        } else if (before !== undefined && Math.abs(before - el.offsetTop) > 0.5) {
          const s = springEl(el, { y: before - el.offsetTop }, { preset: "smooth" });
          s.jump({ y: before - el.offsetTop });
          void s.to({ y: 0 });
        }
      }
    }
    known.current = new Set(sig ? sig.split("|") : []);
    tops.current = new Map(items.map((el) => [el.dataset.key!, el.offsetTop]));
  }, [container, sig]);
}
