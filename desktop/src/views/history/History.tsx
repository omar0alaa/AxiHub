/**
 * Notification history (DESIGN.md 7.3): the device (its face) on the left on wide windows; on the right a
 * sticky head with the title, a search field that filters as you type and highlights matches, and app
 * chips; below, day headings and the notifications as paper slips with the time on the right.
 */
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { errorMessage, type HistoryApp, type NotificationItem } from "../../api/contract";
import { useNav } from "../../app/nav";
import { applyChange, groupByDay, mergeItems, oldestSeq } from "../../lib/notifications";
import { useHub, useHubContext } from "../../state/hub";
import { Device } from "../../tabletop/Device";
import { sinceWords, type DeskDevice } from "../../tabletop/deskDevice";
import { Face } from "../../tabletop/Face";
import { measure } from "../../tabletop/models";
import { useDesk } from "../../tabletop/useDesk";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";
import { AppTileBox, StateLine } from "../common";
import { NoteSlip } from "../device/NoteSlip";

const PAGE = 40;

export function HistoryPage({ id }: { id: string }) {
  const desk = useDesk();
  const d = desk.byId[id];
  if (!d) return null;
  return <History d={d} />;
}

function Mini({ d }: { d: DeskDevice }) {
  const desk = useDesk();
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const m = () => setSize({ w: el.clientWidth, h: el.clientHeight });
    m();
    const ro = new ResizeObserver(m);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const k1 = measure(d, 1);
  const k = size ? Math.max(3, Math.min((size.w - 40) / k1.w, (size.h - 100) / k1.h, 360 / k1.h)) : 0;
  const g = k ? measure(d, k) : null;
  return (
    <div className="mini" ref={box} aria-hidden="true">
      {g && size ? (
        <>
          <div style={{ position: "absolute", left: (size.w - g.w) / 2, top: 24 }}>
            <Device device={d} k={k} off={d.state === "offline"} face={<Face d={d} data={desk.face(d.id)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />
          </div>
          <p className="meta" style={{ position: "absolute", left: 0, right: 0, top: 24 + g.h + 18, textAlign: "center", display: "flex", gap: 6, justifyContent: "center", alignItems: "center" }}>
            <StateLine d={d} short />
          </p>
        </>
      ) : null}
    </div>
  );
}

function History({ d }: { d: DeskDevice }) {
  const { go } = useNav();
  const { api, store } = useHubContext();
  const settings = useHub((s) => s.notificationSettings);
  const version = useHub((s) => s.historyVersion[d.id] ?? 0);
  const toast = useToast();
  const { busy, run } = useRun();
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");
  const [appId, setAppId] = useState<string | null>(null);
  const [apps, setApps] = useState<HistoryApp[]>([]);
  const [page, setPage] = useState<{ key: string; items: NotificationItem[]; hasMore: boolean; error: string | null }>({ key: "", items: [], hasMore: false, error: null });
  const [more_, setMore] = useState(false);
  const [clearing, setClearing] = useState(false);
  const days = settings?.history_days ?? 30;
  const filter = useMemo(() => ({ query, appId }), [query, appId]);
  const want = JSON.stringify([d.id, query, appId, version]);
  const items = page.items;
  const hasMore = page.hasMore;
  const error = page.error;
  const loading = page.key !== want || more_;
  const setItems = (fn: (l: NotificationItem[]) => NotificationItem[]) => setPage((p) => ({ ...p, items: fn(p.items) }));

  useEffect(() => {
    const t = window.setTimeout(() => setQuery(input.trim()), 200);
    return () => window.clearTimeout(t);
  }, [input]);

  const loadApps = useCallback(() => {
    void api.list_notification_history_apps(d.id).then(
      (list) => {
        setApps(list);
        setAppId((cur) => (cur && !list.some((a) => a.app_id === cur) ? null : cur));
      },
      () => {},
    );
  }, [api, d.id]);
  useEffect(loadApps, [loadApps, version]);

  useEffect(() => {
    let off = false;
    api.list_notifications(d.id, "all", null, PAGE, filter.query || null, filter.appId).then(
      (list) => !off && setPage({ key: want, items: list, hasMore: list.length === PAGE, error: null }),
      (err) => !off && setPage((p) => ({ ...p, key: want, error: errorMessage(err) })),
    );
    return () => {
      off = true;
    };
  }, [api, d.id, filter, want]);

  useEffect(
    () =>
      store.onNotification(({ item, stored }) => {
        if (item.source !== d.id) return;
        loadApps();
        if (!stored) setItems((l) => l.filter((i) => i.key !== item.key));
        else setItems((l) => applyChange(l, item, { filter: { query: filter.query, appId: filter.appId }, keepDismissed: true }));
      }),
    [store, d.id, filter, loadApps],
  );

  const more = async () => {
    setMore(true);
    try {
      const next = await api.list_notifications(d.id, "all", oldestSeq(items), PAGE, filter.query || null, filter.appId);
      setPage((p) => ({ ...p, items: mergeItems(p.items, next), hasMore: next.length === PAGE }));
    } catch (err) {
      setPage((p) => ({ ...p, error: errorMessage(err) }));
    } finally {
      setMore(false);
    }
  };

  const groups = useMemo(() => groupByDay(items), [items]);
  const offline = d.state !== "online";
  const filtered = !!query || !!appId;
  const since = sinceWords(d.lastSeen);

  return (
    <section className="page hist" aria-labelledby="hi-h">
      <aside className="hist-side">
        <button className="backlink" type="button" onClick={() => go({ view: "device", id: d.id })}>
          <Icon name="back" size={18} />
          {d.name}
        </button>
        <Mini d={d} />
      </aside>
      <div className="hist-main">
        <div className="hist-tools">
          <button className="backlink backlink--narrow" type="button" onClick={() => go({ view: "device", id: d.id })}>
            <Icon name="back" size={18} />
            {d.name}
          </button>
          <h1 id="hi-h" className="h-display">
            Notifications from {d.name}
          </h1>
          <div className="row" role="search">
            <label className="search">
              <Icon name="search" size={18} />
              <span className="vh">Search notifications</span>
              <input className="field" type="search" placeholder={`Search ${d.name}’s notifications`} value={input} onChange={(e) => setInput(e.target.value)} autoComplete="off" spellCheck={false} />
            </label>
            <Btn kind="quiet" size="sm" icon="trash" onClick={() => setClearing(true)}>
              Clear…
            </Btn>
          </div>
          {apps.length ? (
            <div className="appchips" role="group" aria-label="Filter by app">
              {[...apps]
                .sort((a, b) => b.count - a.count)
                .map((a) => (
                  <button key={a.app_id} className="appchip" type="button" aria-pressed={appId === a.app_id} onClick={() => setAppId((cur) => (cur === a.app_id ? null : a.app_id))}>
                    <AppTileBox item={a} />
                    {a.app_name} <em>{a.count}</em>
                  </button>
                ))}
            </div>
          ) : null}
        </div>
        <div className="hist-body" aria-live="polite">
          {offline ? (
            <p className="hist-note">
              <Icon name="moon" size={18} />
              <span>
                <b>{d.name} is asleep.</b> You’re reading this PC’s copy{since ? `, up to date until ${since}` : ""}.
              </span>
            </p>
          ) : null}
          {filtered && !loading ? (
            <p className="found">
              {items.length}
              {hasMore ? "+" : ""} {items.length === 1 ? "notification" : "notifications"}
              {query ? ` matching “${query}”` : ""}
              {appId ? ` from ${apps.find((a) => a.app_id === appId)?.app_name ?? "this app"}` : ""} in the last {days} days
            </p>
          ) : null}
          {error ? (
            <p className="empty" role="alert">
              Couldn’t load the history: {error}
            </p>
          ) : null}
          {!loading && !items.length && !error ? (
            <p className="empty" style={{ maxWidth: 760 }}>
              No notifications{query ? ` matching “${query}”` : ""}. History keeps {days} days.
            </p>
          ) : null}
          {groups.map((g) => (
            <div key={g.key}>
              <h2 className="day">{g.label}</h2>
              <div className="hist-list">
                {g.items.map((n) => (
                  <NoteSlip key={n.key} item={n} deviceName={d.name} awake={!offline} query={query} history />
                ))}
              </div>
            </div>
          ))}
          {hasMore ? (
            <div className="loadmore">
              <Btn busy={loading} onClick={() => void more()}>
                Show older
              </Btn>
            </div>
          ) : null}
        </div>
      </div>
      <Dialog
        open={clearing}
        title={`Clear ${d.name}’s history on this PC?`}
        onEscape={() => setClearing(false)}
        actions={
          <>
            <Btn data-autofocus onClick={() => setClearing(false)}>
              Cancel
            </Btn>
            <Btn
              kind="danger"
              busy={busy === "clear"}
              onClick={() =>
                void run("clear", "Couldn’t clear it", async () => {
                  await api.clear_notification_history(d.id);
                  setClearing(false);
                  toast({ icon: "check", title: "History cleared on this PC", timeout: 3000 });
                })
              }
            >
              Clear history
            </Btn>
          </>
        }
      >
        <p>Past notifications from {d.name} are deleted from this PC. Notifications still showing on {d.name} stay.</p>
      </Dialog>
    </section>
  );
}
