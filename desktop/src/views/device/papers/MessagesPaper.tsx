/**
 * The Messages paper (spec/phase3.md 2): the phone's conversations on one sheet of paper, the list on the left and
 * the conversation on the right (one pane at a time when the paper is under 760 px wide).
 *
 * - **List**: search (`/` focuses it; `list_sms_threads(query)`, with the message that matched shown and marked),
 *   New, the rows (Up/Down move, Enter opens), more rows as the list scrolls to its end.
 * - **Conversation**: days and runs of bubbles, your own in ink; under your newest "Sent 21:45", or where a send
 *   is (`sms_send_changed`: waiting, sending, not sent with Try again); MMS as their text with the parts not
 *   carried; a one-time code with Copy. Opening a conversation with unread messages marks it read.
 * - **Composer**: the SIM chip on a phone with two SIMs, a field that grows to six lines (Enter sends, Shift+Enter
 *   is a new line, Escape leaves it), Send. While the phone is asleep a note stands in its place: nothing is
 *   queued for later (the contract sends only to a connected phone).
 * - **New message**: To, with the people the phone's messages and calls name (there is no contact list), a typed
 *   number as its own row, and Send from on a phone with two SIMs.
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { errorMessage, type SimInfo, type SmsMessage, type SmsSendRequest, type SmsThread } from "../../../api/contract";
import { useNav } from "../../../app/nav";
import { conversation, importing, initials, isPhoneNumber, looksLikeNumber, oneTimeCode, peopleFrom, rowView, searchSentence, sendLine, simLabel, suggest, threadName, type Person } from "../../../lib/messages";
import { reducedMotion, springEl } from "../../../motion/spring";
import { useHub, useHubContext } from "../../../state/hub";
import type { DeskDevice } from "../../../tabletop/deskDevice";
import { Seg3 } from "../../../ui/controls";
import { Icon } from "../../../ui/icons";
import { useMenu } from "../../../ui/Menu";
import { useToast } from "../../../ui/Toasts";
import { Highlight } from "../../common";
import { Avatar } from "./avatar";
import "../../../styles/p3-messages.css";

const PAGE = 50;
const NO_THREADS: readonly SmsThread[] = [];

/** The conversation on screen now, if any: a text arriving there needs no toast (spec 2.7). */
export let shownConversation: { source: string; thread: string } | null = null;

/** The phone's bulk changes (backfills, imports) as they arrive, per phone: the first-import note reads them. */
const bulk = new Map<string, number[]>();
/** When this PC last marked a conversation read: the bulk change that follows is not an import. */
let markedAt = 0;

function useImportNote(source: string): boolean {
  const { api } = useHubContext();
  const [on, setOn] = useState(() => importing(bulk.get(source) ?? [], Date.now()));
  useEffect(() => {
    let timer = 0;
    const check = () => {
      const now = Date.now();
      const v = importing(bulk.get(source) ?? [], now);
      setOn(v);
      window.clearTimeout(timer);
      if (v) timer = window.setTimeout(check, 1500);
    };
    let off: (() => void) | undefined;
    let gone = false;
    void api
      .on("sms_history_changed", (e) => {
        if (e.source !== source || Date.now() - markedAt < 2000) return;
        const list = [...(bulk.get(source) ?? []), Date.now()].slice(-20);
        bulk.set(source, list);
        check();
      })
      .then((u) => (gone ? u() : (off = u)));
    return () => {
      gone = true;
      off?.();
      window.clearTimeout(timer);
    };
  }, [api, source]);
  return on;
}

interface Pending {
  req: SmsSendRequest;
  thread: string | null;
}

export function MessagesPaper({ d, thread, compose }: { d: DeskDevice; thread?: string; compose?: boolean }) {
  const { api, store } = useHubContext();
  const { go } = useNav();
  const toast = useToast();
  const source = d.id;
  const asleep = d.state !== "online";
  const version = useHub((s) => s.smsVersion[source] ?? 0);
  const held = useHub((s) => s.smsThreads[source] ?? NO_THREADS);
  const sims = useHub((s) => s.sims[source]);
  const sends = useHub((s) => s.sends);
  const callHistory = useHub((s) => s.callHistory[source]);
  const importNote = useImportNote(source);

  // ---- the list
  const [query, setQuery] = useState("");
  const [q, setQ] = useState("");
  const [found, setFound] = useState<SmsThread[] | null>(null);
  const [more, setMore] = useState<SmsThread[]>([]);
  const [end, setEnd] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => setQ(query.trim()), 160);
    return () => window.clearTimeout(t);
  }, [query]);
  useEffect(() => {
    let off = false;
    if (!q) {
      void Promise.resolve().then(() => !off && setFound(null));
      return () => {
        off = true;
      };
    }
    void api
      .list_sms_threads(source, null, null, PAGE, q)
      .then((list) => !off && setFound(list))
      .catch(() => !off && setFound([]));
    return () => {
      off = true;
    };
  }, [api, source, q, version]);
  // Pages beyond the store's first one start again after any change.
  useEffect(() => {
    void Promise.resolve().then(() => {
      setMore([]);
      setEnd(false);
    });
  }, [version]);
  const threads = useMemo(() => {
    if (found) return found;
    const seen = new Set(held.map((t) => t.thread));
    return [...held, ...more.filter((t) => !seen.has(t.thread))];
  }, [found, held, more]);
  const loadMore = useCallback(() => {
    if (found || end || held.length < PAGE) return;
    const last = threads[threads.length - 1];
    if (!last) return;
    void api.list_sms_threads(source, last.last.time, last.thread, PAGE, null).then((list) => {
      if (list.length < PAGE) setEnd(true);
      setMore((m) => [...m, ...list]);
    });
  }, [api, source, found, end, held.length, threads]);

  // ---- which conversation
  const [open, setOpen] = useState<string | null>(thread ?? null);
  const [composing, setComposing] = useState(!!compose && !thread);
  const [pane, setPane] = useState<"list" | "thread">(thread || compose ? "thread" : "list");
  useEffect(() => {
    if (thread) {
      void Promise.resolve().then(() => {
        setOpen(thread);
        setComposing(false);
        setPane("thread");
      });
    }
  }, [thread]);
  const current = open ?? (composing ? null : (threads[0]?.thread ?? null));
  const t = threads.find((x) => x.thread === current) ?? held.find((x) => x.thread === current) ?? null;

  // Opening a conversation with unread messages marks it read (here at once, and on the phone).
  useEffect(() => {
    if (!t || t.unread === 0) return;
    markedAt = Date.now();
    void api.sms_mark_read(source, t.thread).catch(() => {});
  }, [api, source, t]);

  const choose = (id: string) => {
    setOpen(id);
    setComposing(false);
    setPane("thread");
    window.requestAnimationFrame(() => {
      const el = document.querySelector<HTMLElement>(".msgs .mthread");
      if (el && !reducedMotion()) {
        const s = springEl(el, { x: 12, opacity: 0 }, { preset: "smooth" });
        s.jump({ x: 12, opacity: 0 });
        void s.to({ x: 0, opacity: 1 }).then(() => {
          if (s.settled()) el.style.transform = "";
        });
      }
      document.querySelector<HTMLTextAreaElement>(".msgs .cfield")?.focus({ preventScroll: true });
    });
  };

  // ---- sending
  const [pending, setPending] = useState<Pending[]>([]);
  const send = async (address: string, body: string, sim: number | null, threadId: string | null) => {
    try {
      const req = await api.send_sms(source, address, body, sim);
      store.trackSend(req);
      setPending((p) => [...p, { req, thread: threadId }]);
      return req;
    } catch (err) {
      toast({ bad: true, icon: "warn", title: `Couldn’t send it from ${d.name}`, text: errorMessage(err), wrap: true });
      return null;
    }
  };
  const retry = (r: SmsSendRequest, threadId: string | null) => {
    setPending((p) => p.filter((x) => x.req.request_id !== r.request_id));
    void send(r.address, r.body, r.sim, threadId);
  };

  // ---- the list's keyboard: `/` focuses search
  const searchRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "/" || e.ctrlKey || e.metaKey || e.altKey) return;
      const a = document.activeElement as HTMLElement | null;
      if (a && (a.tagName === "INPUT" || a.tagName === "TEXTAREA" || a.tagName === "CANVAS" || a.isContentEditable)) return;
      e.preventDefault();
      setPane("list");
      searchRef.current?.focus();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const people = useMemo(() => peopleFrom(held, callHistory ?? []), [held, callHistory]);

  // A text to someone new: once the phone reports the message, its conversation opens.
  const waitingFor = pending.filter((p) => p.thread === null || p.thread.startsWith("new:")).map((p) => sends[p.req.request_id]?.message_id).find((id) => !!id);
  const arrived = waitingFor ? threads.find((x) => x.last.id === waitingFor) : undefined;
  useEffect(() => {
    if (!arrived) return;
    const id = arrived.thread;
    void Promise.resolve().then(() => {
      setPending((p) => p.map((x) => (x.req.message_id === waitingFor || sends[x.req.request_id]?.message_id === waitingFor ? { ...x, thread: id } : x)));
      choose(id);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [arrived?.thread]);

  return (
    <div className={`msgs${pane === "list" ? " show-list" : ""}`}>
      <List
        d={d}
        threads={threads}
        current={composing ? null : current}
        query={query}
        searching={!!q}
        importNote={importNote}
        searchRef={searchRef}
        onQuery={setQuery}
        onChoose={choose}
        onNew={() => {
          setComposing(true);
          setOpen(null);
          setPane("thread");
          window.requestAnimationFrame(() => document.querySelector<HTMLInputElement>(".msgs [data-newto]")?.focus());
        }}
        onEnd={loadMore}
        asleep={asleep}
      />
      <section className="mthread" aria-label="Conversation">
        {composing ? (
          <NewMessage
            d={d}
            people={people}
            sims={sims ?? []}
            asleep={asleep}
            onCancel={() => setComposing(false)}
            onBack={() => {
              setComposing(false);
              setPane("list");
            }}
            onOpen={choose}
            onSend={async (address, body, sim) => {
              const r = await send(address, body, sim, null);
              if (!r) return;
              const known = threads.find((x) => x.addresses.some((a) => a.replace(/\s/g, "") === address.replace(/\s/g, "")));
              if (known) choose(known.thread);
              else setPending((p) => p.map((x) => (x.req.request_id === r.request_id ? { ...x, thread: `new:${address}` } : x)));
            }}
            pending={pending.filter((p) => p.thread === null).map((p) => sends[p.req.request_id] ?? p.req)}
          />
        ) : t ? (
          <Conversation
            key={t.thread}
            d={d}
            t={t}
            sims={sims ?? []}
            version={version}
            asleep={asleep}
            pending={pending.filter((p) => p.thread === t.thread).map((p) => sends[p.req.request_id] ?? p.req)}
            onBack={() => setPane("list")}
            onSend={(body, sim) => void send(t.addresses[0] ?? t.last.address, body, sim, t.thread)}
            onRetry={(r) => retry(r, t.thread)}
            onCall={(number, sim) =>
              void api.call_dial(source, number, sim).catch((err) => toast({ bad: true, icon: "warn", title: `Couldn’t call from ${d.name}`, text: errorMessage(err), wrap: true }))
            }
            onOpenCalls={() => go({ view: "device", id: d.id, paper: "calls" })}
          />
        ) : (
          <div className="mpick">
            <p>{threads.length ? "Choose a conversation." : `No messages from ${d.name} yet.`}</p>
          </div>
        )}
      </section>
    </div>
  );
}

// ---------------------------------------------------------------- the list

interface ListProps {
  d: DeskDevice;
  threads: readonly SmsThread[];
  current: string | null;
  query: string;
  searching: boolean;
  importNote: boolean;
  asleep: boolean;
  searchRef: React.RefObject<HTMLInputElement | null>;
  onQuery: (q: string) => void;
  onChoose: (thread: string) => void;
  onNew: () => void;
  onEnd: () => void;
}

function List({ d, threads, current, query, searching, importNote, asleep, searchRef, onQuery, onChoose, onNew, onEnd }: ListProps) {
  const rows = useRef<HTMLDivElement>(null);
  const [now] = useState(() => Date.now());
  const onKey = (e: ReactKeyboardEvent) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const all = [...(rows.current?.querySelectorAll<HTMLButtonElement>(".mrow") ?? [])];
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    const n = all[Math.max(0, Math.min(all.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (n) {
      e.preventDefault();
      n.focus();
    }
  };
  const why = asleep ? `${d.name} is asleep: sending needs it awake` : undefined;
  return (
    <section className="mlist" aria-label="Conversations">
      <div className="mlist-h">
        <label className="search">
          <Icon name="search" size={18} />
          <span className="vh">Search messages</span>
          <input
            ref={searchRef}
            className="field"
            type="search"
            placeholder="Search messages"
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape" && query) {
                e.preventDefault();
                e.stopPropagation();
                onQuery("");
              } else if (e.key === "ArrowDown") {
                e.preventDefault();
                rows.current?.querySelector<HTMLButtonElement>(".mrow")?.focus();
              }
            }}
          />
        </label>
        <button className="btn btn--primary btn--sm" type="button" disabled={asleep} title={why} onClick={onNew}>
          <Icon name="pencil" size={16} />
          New
        </button>
      </div>
      {importNote ? (
        <div className="mimport" role="status">
          <span className="spin" aria-hidden="true" />
          <span>
            <b>Copying older messages from {d.name}.</b> The newest are here already.
          </span>
          <span className="ft-bar ft-bar--indet ink" aria-hidden="true">
            <i />
          </span>
        </div>
      ) : null}
      {searching ? <p className="mfound">{searchSentence(threads.length, query)}</p> : null}
      <div
        className="mrows"
        role="listbox"
        aria-label="Conversations"
        ref={rows}
        onKeyDown={onKey}
        onScroll={(e) => {
          const el = e.currentTarget;
          if (el.scrollTop + el.clientHeight >= el.scrollHeight - 120) onEnd();
        }}
      >
        {threads.map((t) => {
          const r = rowView(t, now);
          const sel = t.thread === current;
          return (
            <button key={t.thread} className={`mrow${r.unread ? " is-unread" : ""}`} type="button" role="option" aria-selected={sel} tabIndex={sel || (!current && t === threads[0]) ? 0 : -1} onClick={() => onChoose(t.thread)}>
              <Avatar initials={r.initials} />
              <span className="mrt">
                <span className="mrn">
                  <b>{searching ? <Highlight text={r.name} q={query} /> : r.name}</b>
                  <time className="tnum">{r.time}</time>
                </span>
                <span className="mrp">
                  <span>{searching ? <Highlight text={r.preview} q={query} /> : r.preview}</span>
                  {r.unread ? (
                    <em className="tnum" aria-label={`${r.unread} unread`}>
                      {r.unread}
                    </em>
                  ) : null}
                </span>
              </span>
            </button>
          );
        })}
      </div>
    </section>
  );
}

// ---------------------------------------------------------------- a conversation

interface ConversationProps {
  d: DeskDevice;
  t: SmsThread;
  sims: readonly SimInfo[];
  version: number;
  asleep: boolean;
  pending: SmsSendRequest[];
  onBack: () => void;
  onSend: (body: string, sim: number | null) => void;
  onRetry: (r: SmsSendRequest) => void;
  onCall: (number: string, sim: number | null) => void;
  onOpenCalls: () => void;
}

function Conversation({ d, t, sims, version, asleep, pending, onBack, onSend, onRetry, onCall }: ConversationProps) {
  const { api, store } = useHubContext();
  const toast = useToast();
  const [msgs, setMsgs] = useState<SmsMessage[]>([]);
  const [older, setOlder] = useState<SmsMessage[]>([]);
  const [now, setNow] = useState(() => Date.now());
  const [copied, setCopied] = useState<string | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const atBottom = useRef(true);
  const [sim, setSim] = useState<number | null>(t.last.sim);
  useEffect(() => {
    shownConversation = { source: t.source, thread: t.thread };
    return () => {
      if (shownConversation?.thread === t.thread) shownConversation = null;
    };
  }, [t.source, t.thread]);

  // Load the newest messages, and again after any change; live ones arrive with sms_changed.
  useEffect(() => {
    let off = false;
    void api.list_sms(t.source, t.thread, null, null, 100).then((list) => {
      if (off) return;
      setMsgs(list);
      setNow(Date.now());
    });
    return () => {
      off = true;
    };
  }, [api, t.source, t.thread, version]);
  useEffect(
    () =>
      store.onSms((e) => {
        if (e.item.source !== t.source || e.item.thread !== t.thread) return;
        setMsgs((list) => [e.item, ...list.filter((m) => m.id !== e.item.id)]);
      }),
    [store, t.source, t.thread],
  );

  const all = useMemo(() => {
    const seen = new Set(msgs.map((m) => m.id));
    return [...msgs, ...older.filter((m) => !seen.has(m.id))];
  }, [msgs, older]);
  const bubbles = useMemo(() => conversation(all, now), [all, now]);
  // Requests not yet shown as a stored message: their own bubbles, with where they are.
  const ids = useMemo(() => new Set(all.map((m) => m.id)), [all]);
  const open = pending.filter((r) => !(r.message_id && ids.has(r.message_id)) && !(r.state === "sent" && !r.message_id));

  // Stay at the bottom when you were there (a new message lands, a send's state changes).
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && atBottom.current) el.scrollTop = el.scrollHeight;
  });
  const lastPendingId = open[open.length - 1]?.request_id;
  useLayoutEffect(() => {
    if (!lastPendingId || reducedMotion()) return;
    const b = scroller.current?.querySelector<HTMLElement>(`[data-req="${lastPendingId}"]`);
    if (!b) return;
    const s = springEl(b, { y: 12, opacity: 0, scale: 0.98 }, { preset: "smooth" });
    s.jump({ y: 12, opacity: 0, scale: 0.98 });
    void s.to({ y: 0, opacity: 1, scale: 1 }).then(() => {
      if (s.settled()) b.style.transform = "";
    });
  }, [lastPendingId]);

  const loadOlder = () => {
    const oldest = all.reduce<SmsMessage | null>((a, m) => (!a || m.time < a.time ? m : a), null);
    if (!oldest || all.length < 100) return;
    void api.list_sms(t.source, t.thread, oldest.time, oldest.id, 100).then((list) => setOlder((o) => [...o, ...list]));
  };

  const name = threadName(t);
  const number = t.addresses[0] ?? t.last.address;
  const curSim = simLabel(sims, sim ?? t.last.sim);
  const callable = isPhoneNumber(number);
  const copy = async (code: string) => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(code);
      toast({ icon: "copy", title: "Code copied", text: "It’s on this PC’s clipboard", timeout: 2500 });
    } catch {
      toast({ bad: true, icon: "warn", title: "Couldn’t copy it" });
    }
  };

  return (
    <>
      <header className="mth">
        <button className="ibtn mback" type="button" aria-label="All conversations" title="All conversations" onClick={onBack}>
          <Icon name="back" size={20} />
        </button>
        <Avatar initials={initials(t.contact_name)} />
        <div className="mthn">
          <h2>{name}</h2>
          <span>
            {t.contact_name ? number : "Not in your contacts"}
            {curSim ? ` · ${curSim} SIM` : ""}
          </span>
        </div>
        {callable ? (
          <button className="btn btn--sm" type="button" disabled={asleep} title={asleep ? `${d.name} is asleep: calling needs it awake` : `Call ${name} from ${d.name}`} onClick={() => onCall(number, sim ?? t.last.sim)}>
            <Icon name="call" size={16} />
            Call
          </button>
        ) : null}
      </header>
      <div
        className="mscroll"
        ref={scroller}
        aria-live="off"
        onScroll={(e) => {
          const el = e.currentTarget;
          atBottom.current = el.scrollTop + el.clientHeight >= el.scrollHeight - 24;
          if (el.scrollTop < 60) loadOlder();
        }}
      >
        {bubbles.map(({ m, day, end, lastOut }) => {
          const code = m.direction === "incoming" ? oneTimeCode(m.body) : null;
          const failed = m.status === "failed";
          return (
            <BubbleGroup key={m.id} day={day}>
              <div className={`bub bub--${m.direction === "incoming" ? "in" : "out"}${failed ? " is-failed" : ""}${end ? " end" : ""}`}>
                {m.body ? <p>{m.body}</p> : null}
                {m.kind === "mms" && m.attachments > 0 ? (
                  <span className="mms">
                    <Icon name="image" size={16} />
                    <span>
                      {m.attachments} attachment{m.attachments === 1 ? "" : "s"} not shown<small>Open {m.attachments === 1 ? "it" : "them"} on {d.name}</small>
                    </span>
                  </span>
                ) : null}
                {code ? (
                  <button className="btn btn--sm bcode" type="button" onClick={() => void copy(code)}>
                    <Icon name={copied === code ? "check" : "copy"} size={15} />
                    {copied === code ? "Copied" : `Copy ${code}`}
                  </button>
                ) : null}
              </div>
              {failed ? (
                <div className="bmeta bmeta--out">
                  <span className="bst bst--fail" role="alert">
                    <Icon name="warn" size={15} />
                    {sendLine("failed", null, d.name, m.time).text}
                    <button className="lnk" type="button" disabled={asleep} onClick={() => onSend(m.body, m.sim)}>
                      Try again
                    </button>
                  </span>
                </div>
              ) : m.direction === "outgoing" && m.status === "sending" ? (
                <div className="bmeta bmeta--out">
                  <span className="bst">
                    <span className="spin" aria-hidden="true" />
                    {sendLine("sending", null, d.name, m.time).text}
                  </span>
                </div>
              ) : end ? (
                <div className={`bmeta bmeta--${m.direction === "incoming" ? "in" : "out"}`}>
                  <time className="tnum">{m.direction === "outgoing" && lastOut && !open.length ? sendLine("sent", null, d.name, m.time).text : bubbleTime(m.time)}</time>
                </div>
              ) : null}
            </BubbleGroup>
          );
        })}
        {open.map((r) => (
          <PendingBubble key={r.request_id} r={r} d={d} onRetry={() => onRetry(r)} asleep={asleep} />
        ))}
      </div>
      <Composer d={d} placeholder={`Text message to ${name}`} sims={sims} sim={sim ?? t.last.sim} onSim={setSim} asleep={asleep} onSend={(body) => onSend(body, sim ?? t.last.sim)} />
    </>
  );
}

function bubbleTime(time: number): string {
  const d = new Date(time);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function BubbleGroup({ day, children }: { day: string | null; children: React.ReactNode }) {
  return (
    <>
      {day ? <h3 className="mday">{day}</h3> : null}
      {children}
    </>
  );
}

/** A message being sent from here: ink, with where it is under it (spec 2.2). */
function PendingBubble({ r, d, onRetry, asleep }: { r: SmsSendRequest; d: DeskDevice; onRetry: () => void; asleep: boolean }) {
  const line = sendLine(r.state, r.error, d.name, r.time);
  return (
    <>
      <div className={`bub bub--out end${r.state === "failed" ? " is-failed" : ""}`} data-req={r.request_id}>
        <p>{r.body}</p>
      </div>
      <div className="bmeta bmeta--out">
        <span className={`bst${line.kind === "failed" ? " bst--fail" : ""}`} role={line.kind === "failed" ? "alert" : "status"}>
          {line.kind === "queued" ? <Icon name="clock" size={15} /> : line.kind === "sending" ? <span className="spin" aria-hidden="true" /> : line.kind === "failed" ? <Icon name="warn" size={15} /> : null}
          {line.text}
          {line.kind === "failed" ? (
            <button className="lnk" type="button" disabled={asleep} onClick={onRetry}>
              Try again
            </button>
          ) : null}
        </span>
      </div>
    </>
  );
}

// ---------------------------------------------------------------- the composer

interface ComposerProps {
  d: DeskDevice;
  placeholder: string;
  sims: readonly SimInfo[];
  /** The SIM it sends from (null: the chip is not shown). */
  sim: number | null;
  onSim?: (slot: number) => void;
  asleep: boolean;
  disabled?: boolean;
  onSend: (body: string) => void;
}

function Composer({ d, placeholder, sims, sim, onSim, asleep, disabled, onSend }: ComposerProps) {
  const [text, setText] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const menu = useMenu();
  useLayoutEffect(() => {
    const ta = field.current;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${Math.min(ta.scrollHeight, 6 * 22 + 22)}px`;
  }, [text]);
  if (asleep)
    return (
      <div className="moff" role="status">
        <Icon name="moon" size={18} />
        <span>
          <b>{d.name} is asleep.</b> You can read every message here. Sending needs it awake.
        </span>
      </div>
    );
  const submit = () => {
    const v = text.trim();
    if (!v || disabled) return;
    onSend(v);
    setText("");
  };
  const label = simLabel(sims, sim);
  return (
    <form
      className="composer"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      {label && onSim ? (
        <button
          className="simchip"
          type="button"
          aria-haspopup="menu"
          title="Send from which SIM"
          aria-label={`Sends from the ${label} SIM. Change`}
          onClick={(e) => menu.open(e.currentTarget, sims.map((s) => ({ label: `${s.label} SIM`, hint: s.slot === sim ? "Now" : undefined, run: () => onSim(s.slot) })))}
        >
          <Icon name="sim" size={16} />
          {label}
        </button>
      ) : null}
      <textarea
        ref={field}
        rows={1}
        className="cfield"
        placeholder={placeholder}
        aria-label={placeholder.replace(/^Text message/, "Message")}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            submit();
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.stopPropagation();
            field.current?.blur();
          }
        }}
      />
      <button className="sendbtn" type="submit" aria-label="Send" title="Send (Enter)" disabled={disabled}>
        <Icon name="send" size={18} />
      </button>
      {menu.node}
    </form>
  );
}

// ---------------------------------------------------------------- new message

interface NewMessageProps {
  d: DeskDevice;
  people: readonly Person[];
  sims: readonly SimInfo[];
  asleep: boolean;
  pending: SmsSendRequest[];
  onCancel: () => void;
  onBack: () => void;
  onOpen: (thread: string) => void;
  onSend: (address: string, body: string, sim: number | null) => Promise<void>;
}

function NewMessage({ d, people, sims, asleep, pending, onCancel, onBack, onOpen, onSend }: NewMessageProps) {
  const [to, setTo] = useState("");
  const [picked, setPicked] = useState<Person | null>(null);
  const [sim, setSim] = useState<number | null>(sims[0]?.slot ?? null);
  const typed = to.trim();
  const sug = suggest(people, typed);
  const asNumber = looksLikeNumber(typed);
  const pick = (p: Person) => {
    if (p.thread) return onOpen(p.thread);
    setPicked(p);
    setTo(p.name ?? p.number);
  };
  const address = picked?.number ?? (asNumber ? typed : null);
  return (
    <>
      <header className="mth mth--new">
        <button className="ibtn mback" type="button" aria-label="All conversations" title="All conversations" onClick={onBack}>
          <Icon name="back" size={20} />
        </button>
        <div className="mthn">
          <h2>New message</h2>
          <span>From {d.name}</span>
        </div>
        <button className="btn btn--sm btn--quiet" type="button" onClick={onCancel}>
          Cancel
        </button>
      </header>
      <div className="tofield">
        <label htmlFor="to-in">To</label>
        <input
          id="to-in"
          className="field"
          placeholder="A name or a number"
          autoComplete="off"
          data-newto
          value={to}
          onChange={(e) => {
            setTo(e.target.value);
            setPicked(null);
          }}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              if (sug[0] && !asNumber) pick(sug[0]);
              else document.querySelector<HTMLTextAreaElement>(".msgs .cfield")?.focus();
            }
          }}
        />
      </div>
      <div className="sugs" role="listbox" aria-label="People you’ve texted or called">
        {picked ? null : (
          <>
            <p className="sugh">{typed ? "Matches" : "People you’ve texted or called"}</p>
            {asNumber ? (
              <button className="sug" type="button" role="option" aria-selected={false} onClick={() => document.querySelector<HTMLTextAreaElement>(".msgs .cfield")?.focus()}>
                <Avatar initials="" />
                <span className="ovt">
                  <b>{typed}</b>
                  <span>A new number</span>
                </span>
              </button>
            ) : null}
            {sug.map((p) => (
              <button key={p.number} className="sug" type="button" role="option" aria-selected={false} onClick={() => pick(p)}>
                <Avatar initials={p.initials} />
                <span className="ovt">
                  <b>{p.name}</b>
                  <span>{p.number}</span>
                </span>
              </button>
            ))}
            {!asNumber && typed && !sug.length ? (
              <p className="sugnone">
                No one called “{typed}” has texted or called {d.name}. Type their number instead.
              </p>
            ) : null}
          </>
        )}
        {pending.map((r) => (
          <p className="sugnone" key={r.request_id} role="status">
            {sendLine(r.state, r.error, d.name, r.time).text}: “{r.body}”
          </p>
        ))}
      </div>
      {sims.length > 1 ? (
        <div className="newsim">
          <span>Send from</span>
          <Seg3 label="Send from which SIM" value={sim === null ? null : String(sim)} onChange={(v) => setSim(Number(v))} options={sims.map((s) => ({ value: String(s.slot), label: s.label, icon: "sim" as const }))} />
        </div>
      ) : null}
      <Composer
        d={d}
        placeholder="Text message"
        sims={sims}
        sim={null}
        asleep={asleep}
        disabled={!address}
        onSend={(body) => {
          if (address) void onSend(address, body, sims.length > 1 ? sim : null);
        }}
      />
    </>
  );
}
