import { ArrowDownToLine, ArrowUpFromLine, Check, FolderOpen, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { errorMessage, isFinishedTransfer, type Transfer } from "../../api/contract";
import { formatClock } from "../../lib/format";
import { formatBytes, transferFraction, transferName, transferRate, transferStatus } from "../../lib/transfers";
import { useHubContext } from "../../state/hub";
import { Button, ICON_STROKE } from "../../ui/primitives";
import { useToast } from "../../ui/Toasts";

/** One transfer: direction, name, what is happening, a progress line while it runs, and its actions. */
export function TransferRow({ transfer, peerName }: { transfer: Transfer; peerName: string }) {
  const { api, shell } = useHubContext();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const [rate, setRate] = useState<number | null>(null);
  const last = useRef<{ at: number; bytes: number } | undefined>(undefined);
  const running = transfer.state === "transferring";
  const incoming = transfer.direction === "incoming";
  const fraction = transferFraction(transfer);

  // Speed from successive progress events, smoothed over at least half a second.
  useEffect(() => {
    if (!running) {
      last.current = undefined;
      return;
    }
    const now = { at: Date.now(), bytes: transfer.bytes_done };
    const r = transferRate(last.current, now);
    if (r !== null || !last.current) {
      if (r !== null) setRate((prev) => (prev === null ? r : prev * 0.6 + r * 0.4));
      last.current = now;
    }
  }, [running, transfer.bytes_done]);

  const act = async (what: string, fn: () => Promise<void>) => {
    setBusy(what);
    try {
      await fn();
    } catch (err) {
      toast({ title: "That did not work", text: errorMessage(err), tone: "error" });
    } finally {
      setBusy(null);
    }
  };

  const Icon = incoming ? ArrowDownToLine : ArrowUpFromLine;
  const saved = transfer.saved_paths[0];

  return (
    <li className="trow" data-state={transfer.state}>
      <Icon className="trow__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
      <div className="trow__body">
        <p className="trow__name" title={transfer.items.map((i) => i.name).join("\n")}>
          {transferName(transfer)}
        </p>
        <p className="trow__status num">
          {transferStatus(transfer, peerName)}
          {running && rate ? ` · ${formatBytes(rate)}/s` : ""}
          {isFinishedTransfer(transfer.state) ? <span className="trow__time"> · {formatClock(transfer.started_at)}</span> : null}
        </p>
        {running || transfer.state === "offered" ? (
          <span
            className="meter"
            role="progressbar"
            aria-label={`${transferName(transfer)}: ${Math.round(fraction * 100)}%`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(fraction * 100)}
          >
            <span className="meter__fill" style={{ transform: `scaleX(${fraction})` }} />
          </span>
        ) : null}
      </div>
      <div className="trow__actions">
        {transfer.state === "offered" && incoming ? (
          <>
            <Button size="sm" busy={busy === "decline"} disabled={busy !== null} onClick={() => act("decline", () => api.decline_transfer(transfer.id))}>
              Decline
            </Button>
            <Button size="sm" variant="primary" icon={<Check strokeWidth={ICON_STROKE} aria-hidden="true" />} busy={busy === "accept"} disabled={busy !== null} onClick={() => act("accept", () => api.accept_transfer(transfer.id))}>
              Accept
            </Button>
          </>
        ) : !isFinishedTransfer(transfer.state) ? (
          <Button size="sm" variant="ghost" icon={<X strokeWidth={ICON_STROKE} aria-hidden="true" />} busy={busy === "cancel"} onClick={() => act("cancel", () => api.cancel_transfer(transfer.id))}>
            Cancel
          </Button>
        ) : incoming && transfer.state === "done" && saved ? (
          <Button size="sm" variant="ghost" icon={<FolderOpen strokeWidth={ICON_STROKE} aria-hidden="true" />} busy={busy === "reveal"} onClick={() => act("reveal", () => shell.revealPath(saved))}>
            Show in folder
          </Button>
        ) : null}
      </div>
    </li>
  );
}
