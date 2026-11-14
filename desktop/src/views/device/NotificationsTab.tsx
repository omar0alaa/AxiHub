import { Check, ChevronDown, Search, Trash2 } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { errorMessage, type NotificationItem, type PairedDevice } from "../../api/contract";
import type { Availability } from "../../lib/features";
import { formatRelative } from "../../lib/format";
import { applyChange, groupByDay, mergeItems, oldestSeq, type AppEntry, type HistoryFilter } from "../../lib/notifications";
import { useHub, useHubContext } from "../../state/hub";
import { Dialog } from "../../ui/Dialog";
import { Menu, MenuItem, useMenu } from "../../ui/Menu";
import { Button, ICON_STROKE, Switch } from "../../ui/primitives";
import { Section } from "../../ui/Section";
import { useToast } from "../../ui/Toasts";
import { NotificationRow } from "./NotificationRow";

/** History is loaded in pages of this many. */
export const HISTORY_PAGE = 40;
const EMPTY: NotificationItem[] = [];

export function NotificationsTab({ device, availability, now, onOpenSettings }: { device: PairedDevice; availability: Availability; now: number; onOpenSettings: () => void }) {
  const { api, store } = useHubContext();
  const toast = useToast();
  const active = useHub((s) => s.activeNotifications[device.id] ?? EMPTY);
  const settings = useHub((s) => s.notificationSettings);
  const online = device.state === "online";
  const off = availability.state === "off";
  const [switching, setSwitching] = useState(false);
  const [switchingPopups, setSwitchingPopups] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const [clearing, setClearing] = useState(false);

  const setEnabled = async (enabled: boolean) => {
    setSwitching(true);
    try {
      await api.set_capability_enabled(device.id, "notifications", enabled);
    } catch (err) {
      toast({ title: "Could not change that", text: errorMessage(err), tone: "error" });
    } finally {
      setSwitching(false);
    }
  };

  // The per-device "present as system notifications here" choice is the core's `silent_devices`.
  const popups = !(settings?.silent_devices.includes(device.id) ?? false);
  const setPopups = async (on: boolean) => {
    setSwitchingPopups(true);
    try {
      // The patch replaces the whole list, so it is built from the newest one.
      const current = store.getState().notificationSettings?.silent_devices ?? [];
      const silent_devices = on ? current.filter((id) => id !== device.id) : [...new Set([...current, device.id])];
      store.setNotificationSettings(await api.update_notification_settings({ silent_devices }));
    } catch (err) {
      toast({ title: "Could not change that", text: errorMessage(err), tone: "error" });
    } finally {
      setSwitchingPopups(false);
    }
  };

  const clear = async () => {
    setClearing(true);
    try {
      await api.clear_notification_history(device.id);
      setConfirmClear(false);
      toast({ title: "History cleared", text: `This computer's copy of ${device.name}'s notifications is gone.` });
    } catch (err) {
      toast({ title: "Could not clear the history", text: errorMessage(err), tone: "error" });
    } finally {
      setClearing(false);
    }
  };

  return (
    <>
      {!online ? (
        <p className="state-note" role="note">
          <strong>{device.name} is offline.</strong> What you see is this computer&rsquo;s copy
          {device.last_seen ? `, as of ${formatRelative(device.last_seen, now)}` : ""}. Replies need it online; a dismissal is delivered when it is back.
        </p>
      ) : null}
      {off ? (
        <p className="state-note" role="note">
          <strong>Off for {device.name}.</strong> New notifications from it are not shown or kept here. The history below is what arrived before.
        </p>
      ) : null}

      {!off ? (
        <Section title="Active" aside={active.length > 0 ? <span className="section__meta num">{active.length}</span> : undefined}>
          {active.length === 0 ? (
            <p className="note">Nothing active on {device.name}{online ? " right now" : " when it was last connected"}.</p>
          ) : (
            <ul className="nlist">
              {active.map((item) => (
                <NotificationRow key={item.key} item={item} deviceName={device.name} online={online} mode="active" now={now} />
              ))}
            </ul>
          )}
        </Section>
      ) : null}

      <NotificationHistory device={device} now={now} historyDays={settings?.history_days ?? null} />

      <Section title="On this computer">
        <div className="setting">
          <div className="setting__text">
            <span className="setting__title" id="notif-show-title">
              Receive {device.name}&rsquo;s notifications
            </span>
            <span className="setting__desc" id="notif-show-desc">
              Off: new ones are neither shown nor kept on this computer, and {device.name} stops sending them here.
            </span>
          </div>
          <div className="setting__control">
            <Switch checked={!off} disabled={switching} label={`Receive ${device.name}'s notifications`} describedBy="notif-show-desc" onChange={setEnabled} />
          </div>
        </div>
        <div className="setting">
          <div className="setting__text">
            <span className="setting__title" id="notif-popups-title">
              Show them as system notifications
            </span>
            <span className="setting__desc" id="notif-popups-desc">
              New ones pop up on this computer, with a reply box where the app allows it. Off: they still arrive and are kept on this page.
              {settings && !settings.show_from_others ? (
                <>
                  {" "}
                  Pop-ups are off for every device in{" "}
                  <button type="button" className="link-button" onClick={onOpenSettings}>
                    Settings
                  </button>
                  .
                </>
              ) : null}
            </span>
          </div>
          <div className="setting__control">
            <Switch
              checked={popups}
              disabled={off || !settings || switchingPopups}
              label={`Show ${device.name}'s notifications as system notifications`}
              describedBy="notif-popups-desc"
              onChange={setPopups}
            />
          </div>
        </div>
        <div className="setting">
          <div className="setting__text">
            <span className="setting__title">Clear history on this computer</span>
            <span className="setting__desc">Deletes this computer&rsquo;s copy only. {device.name} and your other devices keep theirs.</span>
          </div>
          <div className="setting__control">
            <Button variant="danger-quiet" icon={<Trash2 strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => setConfirmClear(true)}>
              Clear…
            </Button>
          </div>
        </div>
        <p className="footnote">
          Which apps are shared is chosen on {device.name}. An app set to &ldquo;No history&rdquo; there shows up here while it is active and is forgotten once dismissed; an app set
          to &ldquo;Off&rdquo; never leaves it.
        </p>
      </Section>

      <Dialog open={confirmClear} onCancel={() => !clearing && setConfirmClear(false)} labelledBy="clear-title" describedBy="clear-text" initialFocus="[data-autofocus]">
        <div className="dialog__body">
          <h2 className="dialog__title" id="clear-title">
            Clear {device.name}&rsquo;s history here?
          </h2>
          <p className="dialog__text" id="clear-text">
            Its notification history on this computer is deleted. Active notifications stay. {device.name} keeps its own history.
          </p>
        </div>
        <div className="dialog__actions">
          <Button data-autofocus onClick={() => setConfirmClear(false)} disabled={clearing}>
            Keep it
          </Button>
          <Button variant="danger" busy={clearing} onClick={clear}>
            Clear history
          </Button>
        </div>
      </Dialog>
    </>
  );
}

/** The searchable, filterable history, newest first, grouped by day, loading older pages as it scrolls. */
function NotificationHistory({ device, now, historyDays }: { device: PairedDevice; now: number; historyDays: number | null }) {
  const { api, store } = useHubContext();
  const version = useHub((s) => s.historyVersion[device.id] ?? 0);
  const [queryInput, setQueryInput] = useState("");
  const [query, setQuery] = useState("");
  const [appId, setAppId] = useState<string | null>(null);
  const [retry, setRetry] = useState(0);
  const filter: HistoryFilter = useMemo(() => ({ query, appId }), [query, appId]);
  /** What the list should show: the first page for this filter and this state of the stored history. */
  const wantKey = `${version}|${retry}|${query}|${appId ?? ""}`;
  const [page, setPage] = useState<{ key: string; items: NotificationItem[]; hasMore: boolean; error: string | null }>({ key: "", items: [], hasMore: false, error: null });
  const [loadingMore, setLoadingMore] = useState(false);
  const [apps, setApps] = useState<AppEntry[]>([]);
  const sentinel = useRef<HTMLDivElement>(null);
  const pageRef = useRef(page);
  useEffect(() => {
    pageRef.current = page;
  }, [page]);
  const loading = page.key !== wantKey || loadingMore;
  const { items, hasMore, error } = page;

  // The app filter lists the apps in the stored history (from the core), whenever it may have changed.
  const loadApps = useCallback(
    () =>
      api.list_notification_history_apps(device.id).then(
        (list) => {
          const entries = list.map(({ app_id, app_name }) => ({ app_id, app_name }));
          setApps(entries);
          // An app whose last notification is gone cannot stay selected.
          setAppId((current) => (current && !entries.some((e) => e.app_id === current) ? null : current));
        },
        () => {},
      ),
    [api, device.id],
  );
  useEffect(() => {
    void loadApps();
  }, [loadApps, version]);

  // Search as you type, without a request per key.
  useEffect(() => {
    const t = setTimeout(() => setQuery(queryInput.trim()), 220);
    return () => clearTimeout(t);
  }, [queryInput]);

  // The first page, again whenever the filter changes or the stored history changed in bulk. The
  // previous list stays on screen until the new one is in, so the page does not jump.
  useEffect(() => {
    let cancelled = false;
    api.list_notifications(device.id, "all", null, HISTORY_PAGE, filter.query || null, filter.appId).then(
      (list) => {
        if (cancelled) return;
        setPage({ key: wantKey, items: list, hasMore: list.length === HISTORY_PAGE, error: null });
      },
      (err) => {
        if (!cancelled) setPage((p) => ({ ...p, key: wantKey, error: errorMessage(err) }));
      },
    );
    return () => {
      cancelled = true;
    };
  }, [api, device.id, filter, wantKey]);

  const loadMore = useCallback(async () => {
    const current = pageRef.current;
    if (!current.hasMore || current.key !== wantKey) return;
    setLoadingMore(true);
    try {
      const more = await api.list_notifications(device.id, "all", oldestSeq(current.items), HISTORY_PAGE, filter.query || null, filter.appId);
      setPage((p) => (p.key === current.key ? { ...p, items: mergeItems(p.items, more), hasMore: more.length === HISTORY_PAGE, error: null } : p));
    } catch (err) {
      setPage((p) => ({ ...p, error: errorMessage(err) }));
    } finally {
      setLoadingMore(false);
    }
  }, [api, device.id, filter, wantKey]);

  // Live changes. `stored` says whether the core still keeps the item: an app set to "No history" is
  // forgotten once dismissed, and an app switched off is removed.
  useEffect(
    () =>
      store.onNotification(({ item, stored }) => {
        if (item.source !== device.id) return;
        void loadApps();
        if (!stored) {
          setPage((p) => ({ ...p, items: p.items.filter((i) => i.key !== item.key) }));
          return;
        }
        setPage((p) => ({ ...p, items: applyChange(p.items, item, { filter, keepDismissed: true }) }));
      }),
    [store, device.id, filter, loadApps],
  );

  // Older pages as the end of the list comes into view.
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !hasMore || loading || error) return;
    const root = document.getElementById("page");
    const observer = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && void loadMore(), { root, rootMargin: "320px 0px" });
    observer.observe(el);
    return () => observer.disconnect();
  }, [hasMore, loading, error, loadMore, items.length]);

  const groups = useMemo(() => groupByDay(items, now), [items, now]);
  const appName = apps.find((a) => a.app_id === appId)?.app_name ?? null;
  const filtered = !!query || !!appId;
  const kept = historyDays ? `the last ${historyDays} ${historyDays === 1 ? "day" : "days"}` : "the history kept here";

  return (
    <Section title="History" aside={historyDays ? <span className="section__meta">Kept {historyDays} days</span> : undefined}>
      <div className="history-tools" role="search">
        <div className="search">
          <Search className="search__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
          <input
            type="search"
            className="input search__input"
            value={queryInput}
            placeholder={`Search ${device.name}`}
            aria-label={`Search ${device.name}'s notifications`}
            autoComplete="off"
            spellCheck={false}
            onChange={(e) => setQueryInput(e.target.value)}
          />
        </div>
        <AppFilter apps={apps} value={appId} onChange={setAppId} />
      </div>

      <div aria-live="polite" aria-busy={loading}>
        {groups.map((g) => (
          <section className="day" key={g.key} aria-label={g.label}>
            <h3 className="day__label">{g.label}</h3>
            <ul className="nlist">
              {g.items.map((item) => (
                <NotificationRow key={item.key} item={item} deviceName={device.name} online={device.state === "online"} mode="history" now={now} />
              ))}
            </ul>
          </section>
        ))}
      </div>

      {error ? (
        <div className="history-end" role="alert">
          <span className="field__error">{error}</span>
          <Button size="sm" onClick={() => (items.length === 0 ? setRetry((r) => r + 1) : void loadMore())}>
            Try again
          </Button>
        </div>
      ) : loading && items.length === 0 ? (
        <p className="history-end">Loading history…</p>
      ) : items.length === 0 ? (
        <p className="history-end">
          {filtered
            ? `Nothing${appName ? ` from ${appName}` : ""}${query ? ` matches “${query}”` : ""} in ${kept}.`
            : `No notifications from ${device.name} in ${kept} yet.`}
        </p>
      ) : hasMore ? (
        <div ref={sentinel} className="history-end" aria-hidden={!loading}>
          {loading ? "Loading older notifications…" : ""}
        </div>
      ) : (
        <p className="history-end">That is everything from {kept}.</p>
      )}
    </Section>
  );
}

function AppFilter({ apps, value, onChange }: { apps: AppEntry[]; value: string | null; onChange: (id: string | null) => void }) {
  const { open, pos, toggle, buttonRef, close } = useMenu("end");
  const current = apps.find((a) => a.app_id === value);
  const pick = (id: string | null) => {
    onChange(id);
    close();
  };
  return (
    <>
      <button ref={buttonRef} type="button" className="btn filter-button" aria-haspopup="menu" aria-expanded={open} onClick={toggle}>
        <span className="filter-button__label">{current ? current.app_name : "All apps"}</span>
        <ChevronDown strokeWidth={ICON_STROKE} aria-hidden="true" />
      </button>
      <Menu open={open} pos={pos} anchor={buttonRef} onClose={close} label="Filter by app">
        <MenuItem kind="radio" checked={value === null} onSelect={() => pick(null)}>
          <span className="menu__check" aria-hidden="true">
            {value === null ? <Check strokeWidth={ICON_STROKE} /> : null}
          </span>
          All apps
        </MenuItem>
        {apps.map((a) => (
          <MenuItem key={a.app_id} kind="radio" checked={value === a.app_id} onSelect={() => pick(a.app_id)}>
            <span className="menu__check" aria-hidden="true">
              {value === a.app_id ? <Check strokeWidth={ICON_STROKE} /> : null}
            </span>
            {a.app_name}
          </MenuItem>
        ))}
      </Menu>
    </>
  );
}
