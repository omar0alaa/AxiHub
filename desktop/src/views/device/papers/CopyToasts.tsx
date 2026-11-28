/**
 * The toast of a copy from another device's files (spec/phase3.md 5.4): it follows the transfer while it runs
 * ("Copying 3 files from Pixel phone", "2.9 of 8.6 MB · to Downloads\AxiHub", a 4 px bar, Cancel) and then
 * says where the files are, with Show in folder. It outlives the Files paper (the copy goes on when you leave),
 * so it is mounted once beside the other toasts and fed through `copyToast`.
 */
import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { createPortal } from "react-dom";
import { fileSize, shortPath } from "../../../lib/files";
import { springEl } from "../../../motion/spring";
import { useHub, useHubContext } from "../../../state/hub";
import { Icon } from "../../../ui/icons";

interface CopyEntry {
  /** The transfer's id. */
  id: string;
  device: string;
  count: number;
  /** The one file's name when there is one. */
  first: string;
}

let entries: CopyEntry[] = [];
const listeners = new Set<() => void>();

function emit() {
  for (const l of [...listeners]) l();
}

/** Shows the toast of a copy that has just started. */
export function copyToast(e: CopyEntry): void {
  entries = [...entries.filter((x) => x.id !== e.id), e];
  emit();
}

function drop(id: string) {
  entries = entries.filter((x) => x.id !== id);
  emit();
}

export function CopyToasts() {
  const list = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => entries,
  );
  const [host, setHost] = useState<HTMLElement | null>(null);
  useEffect(() => queueMicrotask(() => setHost(document.querySelector<HTMLElement>(".toasts"))), []);
  if (!host) return null;
  return createPortal(
    <>
      {list.map((e) => (
        <CopyToast key={e.id} e={e} />
      ))}
    </>,
    host,
  );
}

function CopyToast({ e }: { e: CopyEntry }) {
  const { api, shell } = useHubContext();
  const t = useHub((s) => s.transfers[e.id]);
  const dir = useHub((s) => s.fileSettings?.receive_dir ?? "");
  const el = useRef<HTMLDivElement>(null);
  const [leaving, setLeaving] = useState(false);
  const where = shortPath(dir) || "Downloads\\AxiHub";
  const total = t?.bytes_total ?? 0;
  const doneBytes = t?.bytes_done ?? 0;
  const p = total > 0 ? Math.min(1, doneBytes / total) : 0;
  const finished = t?.state === "done";
  const failed = t?.state === "failed" || t?.state === "cancelled";

  useLayoutEffect(() => {
    const n = el.current;
    if (n) void springEl(n, { y: 24, opacity: 0, scale: 0.98 }, { preset: "bouncy" }).to({ y: 0, opacity: 1, scale: 1 });
  }, []);
  // Done: it says where the files are for a while; stopped: it goes.
  useEffect(() => {
    if (!finished && !failed) return;
    const tm = window.setTimeout(() => setLeaving(true), failed ? 1200 : 5000);
    return () => window.clearTimeout(tm);
  }, [finished, failed]);
  useEffect(() => {
    if (!leaving) return;
    const n = el.current;
    if (!n) return drop(e.id);
    void springEl(n, {}, { preset: "snappy" })
      .to({ opacity: 0, y: 8 }, { preset: "snappy" })
      .then(() => drop(e.id));
  }, [leaving, e.id]);

  const what = e.count === 1 ? e.first : `${e.count} files`;
  const title = finished ? (e.count === 1 ? `${e.first} is in ${where}` : `${e.count} files are in ${where}`) : failed ? `The copy from ${e.device} stopped` : `Copying ${what} from ${e.device}`;
  const line = finished ? "Copied from your device. Transfers keeps a note of it." : failed ? (t?.error ?? "Nothing more is copied.") : `${fileSize(doneBytes)} of ${fileSize(total)} · to ${where}`;
  return (
    <div ref={el} className="toast has-acts toast--prog" aria-live="off">
      <span className="ti">
        <Icon name={finished ? "check" : failed ? "warn" : "down"} size={20} />
      </span>
      <div className="tx">
        <b>{title}</b>
        <span className="tnum">{line}</span>
        {/* Read out at most every tenth, not every update. */}
        <span className="vh" role="status">
          {finished ? title : failed ? title : `${title}, ${Math.floor(p * 10) * 10}%`}
        </span>
        {!finished && !failed ? (
          <span className="tbar" role="progressbar" aria-label={`Copying from ${e.device}`} aria-valuenow={Math.round(p * 100)} aria-valuemin={0} aria-valuemax={100}>
            <i style={{ transform: `scaleX(${p})` }} />
          </span>
        ) : null}
      </div>
      <span className="acts2">
        {finished ? (
          <button className="btn btn--sm btn--sunk" type="button" onClick={() => void shell.revealPath(t?.saved_paths[0] ?? dir).catch(() => {})}>
            Show in folder
          </button>
        ) : !failed ? (
          <button className="btn btn--sm btn--sunk" type="button" onClick={() => void api.cancel_transfer(e.id).catch(() => {})}>
            Cancel
          </button>
        ) : null}
      </span>
    </div>
  );
}
