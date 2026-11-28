/**
 * Activity (desktop-more.md "Activity", spec/phase3.md 7.4): what happened between this PC and the other
 * devices, from the core's record (`list_activity`, kept 30 days, the same on every shell), in plain words.
 * Kind chips and a device row filter it; day groups; a message or handset tile for texts and calls, the
 * device's glyph otherwise, problem rows in danger ink. Never message text: the core never sends it. Copy
 * diagnostics adds versions and connection details; Clear activity empties this PC's record. The core's
 * own log is under "Details for a bug report".
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { errorMessage, type ActivityEntry } from "../../api/contract";
import { diagnostics } from "../../app/diagnostics";
import { useNav } from "../../app/nav";
import { ACT_GROUPS, groupCounts, sentenceOf, tileOf, type ActGroup, type ActNames, type ActSentence } from "../../lib/activity3";
import { formatClock } from "../../lib/format";
import { dayKey, dayLabel } from "../../lib/notifications";
import { useHub, useHubContext, useScreen } from "../../state/hub";
import { Btn } from "../../ui/controls";
import { Dialog } from "../../ui/Dialog";
import { Glyph, Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";

const PAGE = 100;

interface Row {
  e: ActivityEntry;
  s: ActSentence;
}

export function ActivityPage({ group: initialGroup, device: initialDevice }: { group?: ActGroup | "all"; device?: string } = {}) {
  const { back } = useNav();
  const { api, store, shell } = useHubContext();
  const self = useHub((s) => s.self);
  const paired = useHub((s) => s.paired);
  const sims = useHub((s) => s.sims);
  const logs = useHub((s) => s.logs);
  const version = useHub((s) => s.activityVersion);
  const snap = useScreen((s) => s.snapshot);
  const toast = useToast();
  const [filter, setFilter] = useState<ActGroup | "all">(initialGroup ?? "all");
  const [device, setDevice] = useState<string>(initialDevice ?? "all");
  const [entries, setEntries] = useState<ActivityEntry[] | null>(null);
  const [more, setMore] = useState(false);
  const [loading, setLoading] = useState(false);
  const [clearing, setClearing] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    void store.loadLogHistory().catch(() => {});
  }, [store]);

  // The newest page, again whenever the core records something or the device filter changes.
  useEffect(() => {
    let off = false;
    void api.list_activity(device === "all" ? null : device, null, PAGE).then(
      (l) => {
        if (off) return;
        setEntries(l);
        setMore(l.length === PAGE);
      },
      () => !off && setEntries([]),
    );
    return () => {
      off = true;
    };
  }, [api, device, version]);

  const older = useCallback(async () => {
    const last = entries?.[entries.length - 1];
    if (!last) return;
    setLoading(true);
    try {
      const l = await api.list_activity(device === "all" ? null : device, last.id, PAGE);
      setEntries((cur) => [...(cur ?? []), ...l]);
      setMore(l.length === PAGE);
    } finally {
      setLoading(false);
    }
  }, [api, device, entries]);

  const names: ActNames = useMemo(
    () => ({
      name: (id) => (id ? (paired.find((d) => d.id === id)?.name ?? "a device") : "this PC"),
      sims: (id) => (id ? (sims[id] ?? []) : []),
    }),
    [paired, sims],
  );
  const rows: Row[] = useMemo(() => (entries ?? []).map((e) => ({ e, s: sentenceOf(e, names) })), [entries, names]);
  const counts = useMemo(() => groupCounts(rows.map((r) => r.s)), [rows]);
  const shown = filter === "all" ? rows : rows.filter((r) => r.s.group === filter);
  const groups = useMemo(() => {
    const g: { key: string; label: string; items: Row[] }[] = [];
    for (const r of shown) {
      const k = dayKey(r.e.time);
      let grp = g.find((x) => x.key === k);
      if (!grp) g.push((grp = { key: k, label: dayLabel(r.e.time), items: [] }));
      grp.items.push(r);
    }
    return g;
  }, [shown]);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(diagnostics(self, paired, snap, logs, api.kind));
      toast({ icon: "copy", title: "Diagnostics copied", text: "Versions, connection states and errors. No messages, calls, notification text, file names or clipboard contents.", wrap: true, timeout: 5000 });
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Couldn’t copy them", text: errorMessage(err) });
    }
  };
  const clear = async () => {
    setClearing(true);
    try {
      await api.clear_activity(null);
      setEntries([]);
      setMore(false);
      setConfirm(false);
      toast({ icon: "check", title: "Activity cleared on this PC", timeout: 3000 });
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Couldn’t clear it", text: errorMessage(err) });
    } finally {
      setClearing(false);
    }
  };
  const exportLog = async () => {
    setSaving(true);
    try {
      const path = await api.export_logs();
      toast({ icon: "check", title: "The full log is saved", text: path, acts: shell.native ? [{ label: "Show in folder", run: () => void shell.revealPath(path).catch(() => {}) }] : undefined, timeout: 8000 });
    } catch (err) {
      toast({ bad: true, icon: "warn", title: "Couldn’t save the log", text: errorMessage(err) });
    } finally {
      setSaving(false);
    }
  };

  const kindOf = (id: string | null) => (id ? (paired.find((d) => d.id === id)?.device_type ?? "phone") : (self?.device_type ?? "desktop"));

  return (
    <section className="page mp" aria-labelledby="log-h">
      <div className="mp-wrap mp-wrap--narrow">
        <header className="mp-head">
          <div className="tt">
            <button className="backlink" type="button" onClick={back}>
              <Icon name="back" size={18} />
              All devices
            </button>
            <h1 className="h-display" id="log-h">
              Activity
            </h1>
            <p className="mp-sub">What happened between this PC and your other devices, kept for 30 days.</p>
          </div>
          <div className="acts">
            <Btn icon="copy" onClick={() => void copy()}>
              Copy diagnostics
            </Btn>
            <Btn kind="dq" disabled={!rows.length} onClick={() => setConfirm(true)}>
              Clear activity…
            </Btn>
          </div>
        </header>
        <div className="fchips" role="group" aria-label="Show">
          {ACT_GROUPS.map(([k, t]) =>
            counts[k] || k === "all" || k === filter ? (
              <button key={k} className="fchip" type="button" aria-pressed={filter === k} onClick={() => setFilter(k)}>
                {t} <em>{counts[k] ?? 0}</em>
              </button>
            ) : null,
          )}
        </div>
        {paired.length ? (
          <div className="dfilter" role="group" aria-label="Which device">
            <button className="fchip" type="button" aria-pressed={device === "all"} onClick={() => setDevice("all")}>
              All devices
            </button>
            {paired.map((d) => (
              <button key={d.id} className="fchip" type="button" aria-pressed={device === d.id} onClick={() => setDevice(d.id)}>
                <Glyph kind={d.device_type} size={18} />
                {d.name}
              </button>
            ))}
          </div>
        ) : null}
        <div aria-live="polite">
          {entries === null ? (
            <p className="empty">Loading…</p>
          ) : groups.length ? (
            groups.map((g) => (
              <div key={g.key}>
                <h2 className="logday">{g.label}</h2>
                <div className="logcard">
                  {g.items.map(({ e, s }) => {
                    const tile = tileOf(s.group);
                    return (
                      <div key={e.id} className={`lrow${s.group === "problem" ? " bad" : ""}`}>
                        <span className="who" title={names.name(e.device)}>
                          {tile === "device" ? <Glyph kind={kindOf(e.device)} size={22} /> : <Icon name={tile} size={20} />}
                        </span>
                        <div className="what">
                          <p>{s.parts.map((p, i) => (p.b ? <b key={i}>{p.t}</b> : <span key={i}>{p.t}</span>))}</p>
                          {s.sub ? <small>{s.sub}</small> : null}
                        </div>
                        <time className="tnum">{formatClock(e.time)}</time>
                      </div>
                    );
                  })}
                </div>
              </div>
            ))
          ) : (
            <p className="empty">{filter === "all" && device === "all" ? "Nothing has happened yet. Texts, calls, files, copies, connections and screens show up here as they happen." : "Nothing of this kind in the last 30 days."}</p>
          )}
        </div>
        {more ? (
          <div className="actrow">
            <Btn size="sm" busy={loading} onClick={() => void older()}>
              Show older
            </Btn>
          </div>
        ) : null}
        <p className="logfoot">Kept for 30 days, like your notification history. For a bug report, Copy diagnostics adds versions and connection details, never your messages, calls or files.</p>
        <details className="rawlog">
          <summary>Details for a bug report</summary>
          <p className="sub" style={{ margin: "10px 0 0" }}>
            The connection log of this PC, newest last. Copy diagnostics leaves out messages, file names and clipboard contents; this log is for you to read.
          </p>
          <div className="actrow">
            <Btn size="sm" icon="down" busy={saving} onClick={() => void exportLog()}>
              Save the full log
            </Btn>
          </div>
          <div className="logcard">
            {logs.slice(-300).map((l, i) => (
              <div key={i} className={`ln ${l.level}`}>
                <time>{formatClock(l.time, true)}</time>
                <span className="lv">{l.level}</span>
                <span>{l.message}</span>
              </div>
            ))}
          </div>
        </details>
      </div>
      <Dialog
        open={confirm}
        title="Clear activity on this PC?"
        onEscape={() => !clearing && setConfirm(false)}
        actions={
          <>
            <Btn data-autofocus onClick={() => setConfirm(false)}>
              Cancel
            </Btn>
            <Btn kind="danger" busy={clearing} onClick={() => void clear()}>
              Clear activity
            </Btn>
          </>
        }
      >
        <p>The record of what happened between your devices is deleted from this PC. Your devices keep their own records.</p>
      </Dialog>
    </section>
  );
}
