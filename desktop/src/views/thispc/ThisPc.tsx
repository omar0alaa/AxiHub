/**
 * This PC, picked up (desktop-more.md "This PC"): the same kind of page as any other device, with what only
 * this PC has: its name, what it shares, what it received today, and its key.
 */
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { useNav } from "../../app/nav";
import { formatClock } from "../../lib/format";
import { formatBytes, transferName } from "../../lib/transfers";
import { useHub, useHubContext } from "../../state/hub";
import { Device } from "../../tabletop/Device";
import { Face } from "../../tabletop/Face";
import { measure } from "../../tabletop/models";
import { useDesk } from "../../tabletop/useDesk";
import { SELF_ID } from "../../tabletop/deskDevice";
import { Btn, Switch } from "../../ui/controls";
import { Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";
import { FileIcon } from "../common";
import { useWindowWidth } from "../device/DevicePage";

export function NameField({ label = "Name of this PC" }: { label?: string }) {
  const { api, store } = useHubContext();
  const settings = useHub((s) => s.settings);
  const toast = useToast();
  const { busy, run } = useRun();
  const [name, setName] = useState(settings?.device_name ?? "");
  const current = settings?.device_name ?? "";
  const can = !!name.trim() && name.trim() !== current;
  const save = () =>
    void run("name", "Couldn’t rename it", async () => {
      const next = await api.update_settings({ device_name: name.trim() });
      store.setSettings(next);
      toast({ icon: "check", title: `This PC is now “${next.device_name}”`, text: "Your other devices show the new name when they next connect.", timeout: 3500 });
    });
  return (
    <>
      <div className="namefield">
        <input className="field" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && can && save()} aria-label={label} autoComplete="off" maxLength={64} />
        <Btn disabled={!can} busy={busy === "name"} onClick={save}>
          Save
        </Btn>
      </div>
      <p className="fieldnote">Your other devices show this name.</p>
    </>
  );
}

export function Fingerprint({ id }: { id: string }) {
  const groups = (id.slice(0, 32).toUpperCase().match(/.{1,4}/g) ?? []).slice(0, 8);
  return (
    <div className="fp mono" role="img" aria-label={`Device key ${id.toUpperCase().split("").join(" ")}`} title={id}>
      {groups.map((g, i) => (
        <span key={i}>{g}</span>
      ))}
    </div>
  );
}

export function ThisPcPage() {
  const { go, back } = useNav();
  const { api, store, shell } = useHubContext();
  const desk = useDesk();
  const self = useHub((s) => s.self);
  const clip = useHub((s) => s.clipboardSettings);
  const files = useHub((s) => s.fileSettings);
  const notif = useHub((s) => s.notificationSettings);
  const transfers = useHub((s) => s.transfers);
  const { busy, run } = useRun();
  const toast = useToast();
  const winW = useWindowWidth();
  const sceneRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  useLayoutEffect(() => {
    const el = sceneRef.current;
    if (!el) return;
    const m = () => setSize({ w: el.clientWidth, h: el.clientHeight });
    m();
    const ro = new ResizeObserver(m);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const received = useMemo(() => {
    const today = new Date().toDateString();
    return Object.values(transfers)
      .filter((t) => t.direction === "incoming" && t.state === "done" && new Date(t.started_at).toDateString() === today)
      .sort((a, b) => b.started_at - a.started_at);
  }, [transfers]);
  const d = desk.self;
  if (!d || !self) return null;
  const others = desk.devices.length;
  const awake = desk.devices.filter((x) => x.state === "online").length;
  const W = size?.w ?? 800;
  const H = winW < 1100 ? (winW < 640 ? 420 : 470) : (size?.h ?? 520);
  const m1 = measure(d, 1);
  const k = Math.max(4, Math.min((W - 96) / m1.w, ((H - 90) / m1.h) * 0.86, 23));
  const g = measure(d, k);
  const x = (W - g.w) / 2;
  const y = Math.max(12, (H - g.h - 50) * 0.42);
  const folder = files?.receive_dir ?? null;
  const reveal = (p: string) => void shell.revealPath(p).catch(() => toast({ icon: "folder", title: "Couldn’t open the folder" }));
  return (
    <section className="page dview mp-this" aria-labelledby="pc-h">
      <div className="stage">
        <div className="stage-head">
          <button className="backlink" type="button" onClick={back}>
            <Icon name="back" size={18} />
            All devices
          </button>
          <h1 id="pc-h" className="h-hero">
            {d.name}
          </h1>
          <p className="statusline">
            <span>{d.kind === "laptop" ? "This laptop" : "This PC"}</span>
            {d.system ? <span>{d.system}</span> : null}
            {d.network ? <span>{d.network}</span> : null}
            <span>
              <span className="dotlive" aria-hidden="true" />
              {awake} of {others} device{others === 1 ? "" : "s"} connected
            </span>
          </p>
        </div>
        <div className="stage-scene" ref={sceneRef} style={winW < 1100 ? { minHeight: H } : undefined}>
          <div className="scene-desk" aria-hidden="true" style={{ top: y + g.h - 10 }} />
          <div className="stage-obj" style={{ left: x, top: y }} data-slot={SELF_ID}>
            <Device device={d} k={k} face={<Face d={d} data={desk.face(SELF_ID)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />
          </div>
        </div>
      </div>
      <div className="sheet">
        <section className="card" aria-labelledby="t-name">
          <div className="card-h">
            <h2 id="t-name">Its name</h2>
          </div>
          <NameField />
        </section>
        <section className="card" aria-labelledby="t-share">
          <div className="card-h">
            <h2 id="t-share">What it shares</h2>
          </div>
          {clip ? (
            <div className="tgrow">
              <b>Clipboard</b>
              <span>What you copy here goes to your awake devices</span>
              <Switch on={clip.auto_send} label="Share the clipboard" disabled={busy === "clip"} onChange={(v) => void run("clip", "Couldn’t change it", async () => store.setClipboardSettings(await api.update_clipboard_settings({ auto_send: v })))} />
            </div>
          ) : null}
          {files ? (
            <div className="tgrow">
              <b>Ask before saving files</b>
              <span>Off: files from your devices are saved straight away</span>
              <Switch on={!files.auto_accept} label="Ask before saving files" disabled={busy === "files"} onChange={(v) => void run("files", "Couldn’t change it", async () => store.setFileSettings(await api.update_file_settings({ auto_accept: !v })))} />
            </div>
          ) : null}
          {notif ? (
            <div className="tgrow">
              <b>Other devices’ notifications</b>
              <span>Shown here as {self.platform === "linux" ? "desktop" : "Windows"} notifications</span>
              <Switch on={notif.show_from_others} label="Show other devices’ notifications here" disabled={busy === "notif"} onChange={(v) => void run("notif", "Couldn’t change it", async () => store.setNotificationSettings(await api.update_notification_settings({ show_from_others: v })))} />
            </div>
          ) : null}
        </section>
        {files ? (
          <section className="card" aria-labelledby="t-rec">
            <div className="card-h">
              <h2 id="t-rec">Received today</h2>
              {folder ? (
                <button className="lnk" type="button" onClick={() => void shell.openFolder(folder).catch(() => toast({ icon: "folder", title: "Couldn’t open the folder" }))}>
                  <Icon name="folder" size={16} />
                  Open folder
                </button>
              ) : null}
            </div>
            {received.length ? (
              <div className="rfiles">
                {received.map((t) => (
                  <div className="rf" key={t.id}>
                    <FileIcon name={t.items[0]?.name ?? "file"} />
                    <div style={{ minWidth: 0 }}>
                      <span className="nm" title={transferName(t)}>
                        {transferName(t)}
                      </span>
                      <small>
                        From {desk.byId[t.peer]?.name ?? "a device"} · <span className="tnum">{formatClock(t.started_at)}</span> · {formatBytes(t.bytes_total)}
                      </small>
                    </div>
                    {t.saved_paths[0] ? (
                      <Btn size="sm" onClick={() => reveal(t.saved_paths[0]!)}>
                        Show
                      </Btn>
                    ) : null}
                  </div>
                ))}
              </div>
            ) : (
              <p className="empty">Nothing received today.</p>
            )}
          </section>
        ) : null}
        <section className="card" aria-labelledby="t-pair">
          <div className="card-h">
            <h2 id="t-pair">Pairing</h2>
            <span className="meta">
              {others} paired device{others === 1 ? "" : "s"}
            </span>
          </div>
          <p className="fieldnote" style={{ margin: "0 0 10px" }}>
            Its key, which your devices check when they pair. It never changes.
          </p>
          <Fingerprint id={self.id} />
          <div className="actrow">
            <Btn kind="primary" icon="plus" onClick={() => go({ view: "pair" })}>
              Add a device
            </Btn>
            <Btn icon="gear" onClick={() => go({ view: "settings" })}>
              All settings
            </Btn>
          </div>
        </section>
      </div>
    </section>
  );
}
