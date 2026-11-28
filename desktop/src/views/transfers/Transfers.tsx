/**
 * Transfers (desktop-more.md "Transfers"): files moving between this PC and your devices. In progress (with
 * speed and time left, Cancel; files waiting for your answer, Accept and Decline), earlier (Show in folder,
 * Sent, or the reason and Retry), the links of this session, and the receive folder.
 */
import { useMemo } from "react";
import { errorMessage, isFinishedTransfer, type Transfer } from "../../api/contract";
import { useNav } from "../../app/nav";
import { pathsOf, useSend } from "../../app/send";
import { useRates } from "../../app/rates";
import { formatClock } from "../../lib/format";
import { formatBytes, transferFraction, transferName, webUrl } from "../../lib/transfers";
import { reducedMotion, springEl } from "../../motion/spring";
import { useHub, useHubContext } from "../../state/hub";
import { Device } from "../../tabletop/Device";
import { Face } from "../../tabletop/Face";
import { fitK, measure } from "../../tabletop/models";
import { useDesk } from "../../tabletop/useDesk";
import { Btn } from "../../ui/controls";
import { Glyph, Icon } from "../../ui/icons";
import { useToast } from "../../ui/Toasts";
import { useRun } from "../../ui/useRun";
import { FileIcon } from "../common";

function left(t: Transfer, rate: number | null): string {
  if (!rate) return "";
  const s = Math.max(0, (t.bytes_total - t.bytes_done) / rate);
  return s < 60 ? ` · ${Math.ceil(s)} s left` : ` · ${Math.ceil(s / 60)} min left`;
}

export function TransfersPage() {
  const { back, go } = useNav();
  const { api, store, shell } = useHubContext();
  const desk = useDesk();
  const transfers = useHub((s) => s.transfers);
  const links = useHub((s) => s.links);
  const files = useHub((s) => s.fileSettings);
  const toast = useToast();
  const { busy, run } = useRun();
  const { send } = useSend();
  const rates = useRates();

  const all = useMemo(() => Object.values(transfers).sort((a, b) => b.started_at - a.started_at), [transfers]);
  const active = all.filter((t) => !isFinishedTransfer(t.state));
  const finished = all.filter((t) => isFinishedTransfer(t.state));

  const rateOf = (t: Transfer): number | null => rates[t.id] ?? null;

  const name = (id: string) => desk.byId[id]?.name ?? "a device";
  const kind = (id: string) => desk.byId[id]?.kind ?? "phone";
  const reveal = (p: string) => void shell.revealPath(p).catch((err) => toast({ bad: true, icon: "warn", title: "Couldn’t show it", text: errorMessage(err) }));

  const cancel = (t: Transfer, row: HTMLElement | null) =>
    void run(t.id, "Couldn’t cancel it", async () => {
      if (row && !reducedMotion()) await springEl(row, { x: 0, opacity: 1 }, { preset: "snappy" }).to({ x: 30, opacity: 0 });
      await api.cancel_transfer(t.id);
      toast({ icon: "x", title: `Cancelled ${transferName(t)}`, text: `Nothing partial was kept on ${t.direction === "outgoing" ? name(t.peer) : "this PC"}.`, timeout: 3500 });
    });

  const empty = !active.length && !finished.length && !links.length;
  const phone = desk.devices.find((d) => d.kind === "phone") ?? desk.devices[0] ?? desk.self;

  return (
    <section className="page mp" aria-labelledby="xf-h">
      <div className="mp-wrap mp-wrap--narrow">
        <header className="mp-head">
          <div className="tt">
            <button className="backlink" type="button" onClick={back}>
              <Icon name="back" size={18} />
              All devices
            </button>
            <h1 className="h-display" id="xf-h">
              Transfers
            </h1>
            <p className="mp-sub">Files moving between this PC and your devices. Finished ones are listed until AxiHub restarts.</p>
          </div>
          <div className="acts">
            <Btn disabled={!finished.length} busy={busy === "clear"} onClick={() => void run("clear", "Couldn’t clear them", async () => {
              const n = await store.clearFinishedTransfers();
              toast({ icon: "check", title: `Cleared ${n} finished transfer${n === 1 ? "" : "s"}`, text: "The files themselves are untouched.", timeout: 3000 });
            })}>
              Clear finished
            </Btn>
          </div>
        </header>
        {empty ? (
          <div className="emptyscene">
            <div className="pic" aria-hidden="true">
              <div className="minidesk" />
              {phone ? (() => {
                const k = fitK(phone, 120, 112);
                const g = measure(phone, k);
                return <Device device={phone} k={k} face={<Face d={phone} data={desk.face(phone.id)} ctx={{}} glass={{ w: g.screen.w, h: g.screen.h }} />} />;
              })() : null}
            </div>
            <div>
              <h2>Nothing sent or received yet</h2>
              <p>Drag a file onto a device on your desk, or use Send file on a device’s page. Files your devices send you go to {files?.receive_dir ?? "your Downloads folder"}.</p>
              <div className="actrow">
                <Btn kind="primary" onClick={() => go({ view: "home" })}>
                  Go to your devices
                </Btn>
              </div>
            </div>
          </div>
        ) : null}
        {active.length ? (
          <>
            <h2 className="sec">In progress</h2>
            <div className="xcard">
              {active.map((t) => {
                const p = transferFraction(t);
                const rate = rateOf(t);
                const offered = t.state === "offered";
                return (
                  <div className="xrow" key={t.id} data-a={t.id}>
                    <FileIcon name={t.items[0]?.name ?? "file"} />
                    <div style={{ minWidth: 0 }}>
                      <span className="nm" title={transferName(t)}>
                        {transferName(t)}
                      </span>
                      <span className="mt">
                        <Glyph kind={kind(t.peer)} size={16} />
                        <span>
                          {t.direction === "incoming" ? "From" : "To"} {name(t.peer)}
                        </span>
                        <span>·</span>
                        <span className="tnum">
                          {offered
                            ? t.direction === "incoming"
                              ? `Wants to send ${formatBytes(t.bytes_total)}`
                              : `Waiting for ${name(t.peer)} to accept · ${formatBytes(t.bytes_total)}`
                            : `${formatBytes(t.bytes_done)} of ${formatBytes(t.bytes_total)}${rate ? ` · ${formatBytes(rate)}/s` : ""}${left(t, rate)}`}
                        </span>
                      </span>
                      {offered ? null : (
                        <span className="bar" role="progressbar" aria-label={transferName(t)} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(p * 100)}>
                          <i style={{ transform: `scaleX(${p.toFixed(3)})` }} />
                        </span>
                      )}
                    </div>
                    <div className="act">
                      {offered && t.direction === "incoming" ? (
                        <>
                          <Btn busy={busy === `d${t.id}`} onClick={() => void run(`d${t.id}`, "Couldn’t decline it", () => api.decline_transfer(t.id))}>
                            Decline
                          </Btn>
                          <Btn kind="primary" busy={busy === `a${t.id}`} onClick={() => void run(`a${t.id}`, "Couldn’t accept it", () => api.accept_transfer(t.id))}>
                            Accept
                          </Btn>
                        </>
                      ) : (
                        <Btn busy={busy === t.id} onClick={(e) => cancel(t, (e.currentTarget as HTMLElement).closest(".xrow"))}>
                          Cancel
                        </Btn>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </>
        ) : null}
        {finished.length ? (
          <>
            <h2 className="sec">Earlier</h2>
            <div className="xcard">
              {finished.map((t) => {
                const failed = t.state === "failed";
                const paths = failed && t.direction === "outgoing" ? pathsOf(t.id) : null;
                const awake = desk.byId[t.peer]?.state === "online";
                return (
                  <div className={`xrow${failed ? " failed" : ""}`} key={t.id}>
                    <FileIcon name={t.items[0]?.name ?? "file"} />
                    <div style={{ minWidth: 0 }}>
                      <span className="nm" title={transferName(t)}>
                        {transferName(t)}
                      </span>
                      <span className="mt">
                        <Glyph kind={kind(t.peer)} size={16} />
                        <span>
                          {t.direction === "incoming" ? "From" : "To"} {name(t.peer)} · <span className="tnum">{formatClock(t.started_at)}</span>
                          {t.state === "done" ? ` · ${formatBytes(t.bytes_total)}` : ""}
                        </span>
                        {failed ? (
                          <>
                            <span>·</span>
                            <span className="why">
                              Stopped at {Math.round(transferFraction(t) * 100)}%{t.error ? `: ${t.error}` : ""}
                            </span>
                          </>
                        ) : t.state === "declined" ? (
                          <span>· {t.direction === "outgoing" ? `${name(t.peer)} declined it` : "You declined it"}</span>
                        ) : t.state === "cancelled" ? (
                          <span>· Cancelled</span>
                        ) : null}
                      </span>
                    </div>
                    <div className="act">
                      {t.state === "done" && t.direction === "incoming" && t.saved_paths[0] ? (
                        <Btn icon="folder" onClick={() => reveal(t.saved_paths[0]!)}>
                          Show in folder
                        </Btn>
                      ) : t.state === "done" ? (
                        <span className="done">
                          <Icon name="check" size={16} />
                          {t.direction === "incoming" ? "Saved" : "Sent"}
                        </span>
                      ) : paths ? (
                        <Btn icon="refresh" disabled={!awake} why={`${name(t.peer)} is asleep: retrying needs it awake`} onClick={() => void send(t.peer, name(t.peer), paths)}>
                          Retry
                        </Btn>
                      ) : null}
                    </div>
                  </div>
                );
              })}
            </div>
          </>
        ) : null}
        {links.length ? (
          <>
            <h2 className="sec">Links</h2>
            <div className="xcard">
              {links.map((l) => {
                const url = webUrl(l.text);
                return (
                  <div className="xrow" key={l.id}>
                    <span className="ficon file" aria-hidden="true" style={{ display: "grid", placeItems: "center", paddingBottom: 0, background: "var(--paper-2)", boxShadow: "none" }}>
                      <Icon name="link" size={18} />
                    </span>
                    <div style={{ minWidth: 0 }}>
                      <span className="nm" title={l.text}>
                        {l.text}
                      </span>
                      <span className="mt">
                        <Glyph kind={kind(l.device)} size={16} />
                        <span>
                          {l.direction === "in" ? "From" : "To"} {name(l.device)} · <span className="tnum">{formatClock(l.time)}</span>
                        </span>
                      </span>
                    </div>
                    <div className="act">
                      <Btn onClick={() => void navigator.clipboard.writeText(l.text).then(() => toast({ icon: "copy", title: "Copied", timeout: 2000 }))}>Copy</Btn>
                      {url ? (
                        <Btn kind="primary" onClick={() => void shell.openLink(l.text).catch((err) => toast({ bad: true, icon: "warn", title: "Couldn’t open it", text: errorMessage(err) }))}>
                          Open
                        </Btn>
                      ) : null}
                    </div>
                  </div>
                );
              })}
            </div>
          </>
        ) : null}
        {files && !empty ? (
          <div className="xfoot">
            <span className="well">
              <Icon name="folder" size={18} />
              <span title={files.receive_dir}>Received files go to {files.receive_dir}</span>
            </span>
            <Btn onClick={() => void shell.openFolder(files.receive_dir).catch((err) => toast({ bad: true, icon: "warn", title: "Couldn’t open the folder", text: errorMessage(err) }))}>Open folder</Btn>
          </div>
        ) : null}
      </div>
    </section>
  );
}
