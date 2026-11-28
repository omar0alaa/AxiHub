/**
 * Which apps sync (desktop-more.md "Which apps sync"; spec/phase3.md 7.3, which reverses decision 4): the
 * phone's choice for each app, editable from this PC. The list is asked of the phone
 * (`list_remote_notification_apps`); a change is made there (`set_remote_notification_app_mode`) and the phone
 * tells every device, so the list reloads. Notes above the list say why the controls are off: asking the
 * phone, the phone asleep (its choices as last seen), the phone keeping its choices to itself, an older
 * AxiHub on the phone.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage, type HistoryApp, type NotificationApp, type NotificationAppMode } from "../../api/contract";
import { useNav } from "../../app/nav";
import { formatClock } from "../../lib/format";
import { useHub, useHubContext } from "../../state/hub";
import { sinceWords } from "../../tabletop/deskDevice";
import { useDesk } from "../../tabletop/useDesk";
import { Seg3 } from "../../ui/controls";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { AppTileBox, kindNoun } from "../common";

/** Why the controls are off, or "ready". */
export type AppModesState = "asking" | "ready" | "asleep" | "refused" | "old" | "unreachable";

/** A failed request, read from the core's words (`failed` for a refusal and for an older AxiHub). */
export function refusalOf(message: string): "refused" | "old" | null {
  const m = message.toLowerCase();
  if (m.includes("older axihub") || m.includes("cannot do this")) return "old";
  if (m.includes("does not allow") || m.includes("keeps these choices")) return "refused";
  return null;
}

/** What each phone last reported (this run), shown while it is away or refuses. */
const lastLists = new Map<string, { apps: NotificationApp[]; at: number }>();
/** Phones that keep their choices to themselves (learnt from a refused change, this run). */
const refusedBy = new Set<string>();

const MODES: { value: NotificationAppMode; label: string }[] = [
  { value: "sync", label: "Sync" },
  { value: "no_history", label: "No history" },
  { value: "off", label: "Off" },
];

export function AppModesPage({ id, from }: { id: string; from: "device" | "settings" }) {
  const { go } = useNav();
  const { api } = useHubContext();
  const toast = useToast();
  const desk = useDesk();
  const version = useHub((s) => s.remoteAppsVersion[id] ?? 0);
  const d = desk.byId[id];
  const online = d?.state === "online";
  const [apps, setApps] = useState<NotificationApp[] | null>(() => lastLists.get(id)?.apps ?? null);
  // Whether the modes shown are the phone's own (from it, now or earlier this run); otherwise none is marked.
  const [known, setKnown] = useState(() => lastLists.has(id));
  const [counts, setCounts] = useState<Record<string, number>>({});
  const [state, setState] = useState<AppModesState>(online ? "asking" : "asleep");
  const [asOf, setAsOf] = useState<number | null>(() => lastLists.get(id)?.at ?? null);
  const [saved, setSaved] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const savedTimer = useRef(0);

  // What this PC keeps of each app: counts for the line under its name, and the list when the phone can't say.
  useEffect(() => {
    let off = false;
    void api.list_notification_history_apps(id).then(
      (l: HistoryApp[]) => {
        if (off) return;
        setCounts(Object.fromEntries(l.map((a) => [a.app_id, a.count])));
        setApps((cur) => cur ?? l.map((a) => ({ app_id: a.app_id, app_name: a.app_name, mode: "sync" as const, last_seen: null })));
      },
      () => {},
    );
    return () => {
      off = true;
    };
  }, [api, id]);

  const load = useCallback(
    (quiet: boolean) => {
      if (!online) {
        setState("asleep");
        return () => {};
      }
      let off = false;
      if (!quiet) setState("asking");
      void api.list_remote_notification_apps(id).then(
        (l) => {
          if (off) return;
          const sorted = [...l].sort((a, b) => a.app_name.localeCompare(b.app_name));
          lastLists.set(id, { apps: sorted, at: Date.now() });
          setApps(sorted);
          setKnown(true);
          setAsOf(Date.now());
          setState(refusedBy.has(id) ? "refused" : "ready");
        },
        (err) => {
          if (off) return;
          const why = refusalOf(errorMessage(err));
          setState(why ?? "unreachable");
        },
      );
      return () => {
        off = true;
      };
    },
    [api, id, online],
  );
  useEffect(() => {
    let undo: (() => void) | undefined;
    queueMicrotask(() => (undo = load(version > 0)));
    return () => undo?.();
  }, [load, version]);

  if (!d) return null;
  const noun = kindNoun(d.kind);
  const shown = (apps ?? []).filter((a) => !q.trim() || a.app_name.toLowerCase().includes(q.trim().toLowerCase()));
  const locked = state !== "ready";
  const change = async (a: NotificationApp, mode: NotificationAppMode) => {
    const before = apps;
    setApps((cur) => cur?.map((x) => (x.app_id === a.app_id ? { ...x, mode } : x)) ?? cur);
    try {
      await api.set_remote_notification_app_mode(id, a.app_id, mode);
      window.clearTimeout(savedTimer.current);
      setSaved(a.app_id);
      savedTimer.current = window.setTimeout(() => setSaved(null), 2200);
    } catch (err) {
      setApps(before);
      const why = refusalOf(errorMessage(err));
      if (why === "refused") refusedBy.add(id);
      if (why) setState(why);
      else toast({ bad: true, icon: "warn", title: `Couldn’t change it on ${d.name}`, text: errorMessage(err), wrap: true });
    }
  };
  const seen = asOf ?? d.lastSeen;

  return (
    <section className="page mp" aria-labelledby="am-h">
      <div className="mp-wrap mp-wrap--narrow">
        <header className="mp-head">
          <div className="tt">
            <button className="backlink" type="button" onClick={() => go(from === "settings" ? { view: "settings", sec: "notif" } : { view: "device", id })}>
              <Icon name="back" size={18} />
              {from === "settings" ? "Settings" : d.name}
            </button>
            <h1 className="h-display" id="am-h">
              Which apps sync from {d.name}
            </h1>
            <p className="mp-sub">Choose for each app. The choice is kept on {d.name} and applies on all your devices.</p>
          </div>
        </header>
        <div className="am-legend">
          <section className="card" aria-labelledby="am-s">
            <h2 className="vh">What each choice means</h2>
            <h3 id="am-s">
              <Icon name="bell" size={18} />
              Sync
            </h3>
            <p>Shows here and on your other devices, and goes in the history.</p>
          </section>
          <section className="card" aria-labelledby="am-q">
            <h3 id="am-q">
              <Icon name="hist" size={18} />
              No history
            </h3>
            <p>Shows here while it is on the {noun}, and is forgotten once dismissed.</p>
          </section>
          <section className="card" aria-labelledby="am-o">
            <h3 id="am-o">
              <Icon name="x" size={18} />
              Off
            </h3>
            <p>Stays on the {noun}. Nothing is sent or kept.</p>
          </section>
        </div>
        <AppModesNote state={state} name={d.name} noun={noun} asOf={seen} />
        <div className="am-tools">
          <label className="search">
            <Icon name="search" size={18} />
            <span className="vh">Search apps</span>
            <input className="field" type="search" placeholder="Search apps" value={q} onChange={(e) => setQ(e.target.value)} />
          </label>
          <span className="meta" style={{ fontSize: 14 }}>
            {apps ? `${apps.length} app${apps.length === 1 ? " has" : "s have"} sent notifications` : "Loading…"}
          </span>
        </div>
        <div className="amlist" role="list" aria-label="Apps">
          {apps && !shown.length ? (
            <p className="empty" style={{ margin: "12px 0" }}>
              {q.trim() ? `No app called “${q.trim()}” has sent a notification on ${d.name}.` : `No app on ${d.name} has sent a notification yet. Apps switched off on the ${noun} never do.`}
            </p>
          ) : null}
          {shown.map((a) => {
            const n = counts[a.app_id] ?? 0;
            return (
              <div className="amrow" role="listitem" key={a.app_id}>
                <AppTileBox item={a} />
                <div style={{ minWidth: 0 }}>
                  <b>{a.app_name}</b>
                  {saved === a.app_id ? (
                    <small className="am-saved" role="status">
                      <Icon name="check" size={14} />
                      Saved on {d.name}
                    </small>
                  ) : (
                    <small className="tnum">{n ? `${n} notification${n === 1 ? "" : "s"} kept on this PC` : "None kept on this PC"}</small>
                  )}
                </div>
                <Seg3<NotificationAppMode> label={`${a.app_name} notifications`} value={known ? a.mode : null} disabled={locked} onChange={(m) => void change(a, m)} options={MODES} />
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}

function AppModesNote({ state, name, noun, asOf }: { state: AppModesState; name: string; noun: string; asOf: number | null }) {
  switch (state) {
    case "ready":
      return null;
    case "asking":
      return (
        <p className="amnote" role="status">
          <span className="spin" aria-hidden="true" style={{ marginTop: 3 }} />
          <span>Asking {name} for its apps…</span>
        </p>
      );
    case "asleep": {
      const when = asOf ? sinceWords(asOf) : null;
      return (
        <p className="amnote">
          <Icon name="moon" size={18} />
          <span>
            <b>{name} is asleep.</b> {when ? `These are its choices as of ${/^\d\d:\d\d$/.test(when) ? when : `${when} ${formatClock(asOf!)}`}.` : "These are the apps this PC has seen."} You can change them when it wakes.
          </span>
        </p>
      );
    }
    case "refused":
      return (
        <p className="amnote">
          <Icon name="lock" size={18} />
          <span>
            <b>{name} keeps these choices on the {noun}.</b> Change them there, or on the {noun} turn on <b>Let my devices change this</b> in AxiHub › Settings › Notifications.
          </span>
        </p>
      );
    case "old":
      return (
        <p className="amnote">
          <Icon name="refresh" size={18} />
          <span>
            <b>Update AxiHub on {name} to change these from here.</b> Until then, they are shown as the {noun} last reported them.
          </span>
        </p>
      );
    case "unreachable":
      return (
        <p className="amnote">
          <Icon name="warn" size={18} />
          <span>
            <b>{name} didn’t answer.</b> These are its choices as this PC last saw them.
          </span>
        </p>
      );
  }
}
