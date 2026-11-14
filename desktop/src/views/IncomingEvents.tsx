import { BellRing, Check } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { errorMessage, type PairedDevice, type Transfer } from "../api/contract";
import { formatBytes, transferName, webUrl } from "../lib/transfers";
import { useHub, useHubContext } from "../state/hub";
import { Dialog } from "../ui/Dialog";
import { Button, DeviceIcon, ICON_STROKE } from "../ui/primitives";
import { useToast } from "../ui/Toasts";
import type { DeviceTabId } from "../lib/features";

/**
 * What arrives from other devices while the user is anywhere in the app. One rule, the same as
 * for pairing requests:
 *
 * - **A decision someone is waiting for gets a prompt** (a modal, Escape declines): files that need
 *   accepting (automatic accept off), and this computer being rung (Escape stops it).
 * - **Something that arrived and may need a click gets a toast** with that click: a link (Open), a
 *   received file (Show in folder), a transfer that failed. Sent files get one only when their
 *   device's page is not open.
 * - **Everything else is a mark on the device's tab** (the brass dot): new notifications (the system
 *   shows those itself), transfers starting. Clipboard content arrives silently.
 */
export function IncomingEvents({ viewingId, onOpenDevice }: { viewingId: string | null; onOpenDevice: (id: string, tab?: DeviceTabId) => void }) {
  useIncomingToasts(viewingId, onOpenDevice);
  useScreenNotices(onOpenDevice);
  return (
    <>
      <IncomingTransferPrompt />
      <RingingPrompt />
    </>
  );
}

function nameOf(paired: readonly PairedDevice[], id: string): string {
  return paired.find((d) => d.id === id)?.name ?? "A device";
}

function useIncomingToasts(viewingId: string | null, onOpenDevice: (id: string, tab?: DeviceTabId) => void) {
  const { store, shell, api } = useHubContext();
  const toast = useToast();
  const latest = useRef({ viewingId, onOpenDevice });
  useEffect(() => {
    latest.current = { viewingId, onOpenDevice };
  }, [viewingId, onOpenDevice]);

  useEffect(() => {
    const offLink = store.onLink((link) => {
      const name = nameOf(store.getState().paired, link.device);
      const url = webUrl(link.text);
      const copy = () => void navigator.clipboard.writeText(link.text).catch(() => {});
      // "Open at once" is stored by the core and acted on by the shell, whether or not this window is
      // showing (src-tauri/src/phase2/mod.rs `on_link_received`); here it only says so. The mock has no
      // shell behind it, so it stands in for it.
      if (url && store.getState().fileSettings?.open_links) {
        if (api.kind === "mock") void shell.openLink(link.text).catch(() => {});
        toast({ title: `Opened a link from ${name}`, text: url });
        return;
      }
      toast({
        title: url ? `Link from ${name}` : `Text from ${name}`,
        text: link.text.length > 140 ? `${link.text.slice(0, 140)}…` : link.text,
        action: url
          ? { label: "Open", run: () => void shell.openLink(link.text).catch((err) => toast({ title: "Could not open the link", text: errorMessage(err), tone: "error" })) }
          : { label: "Copy", run: copy },
        duration: 12_000,
      });
    });

    const offTransfer = store.onTransfer(({ transfer, previous }) => {
      if (previous?.state === transfer.state) return;
      const name = nameOf(store.getState().paired, transfer.peer);
      const what = transferName(transfer);
      const incoming = transfer.direction === "incoming";
      if (transfer.state === "done" && incoming) {
        const saved = transfer.saved_paths[0];
        toast({
          title: `Received ${what}`,
          text: `From ${name} · ${formatBytes(transfer.bytes_total)}`,
          action: saved ? { label: "Show in folder", run: () => void shell.revealPath(saved).catch((err) => toast({ title: "Could not show it", text: errorMessage(err), tone: "error" })) } : undefined,
          duration: 10_000,
        });
      } else if (transfer.state === "done" && latest.current.viewingId !== transfer.peer) {
        toast({ title: `Sent ${what} to ${name}` });
      } else if (transfer.state === "failed") {
        toast({
          title: incoming ? `Receiving from ${name} failed` : `Sending to ${name} failed`,
          text: transfer.error ? `${transfer.error.charAt(0).toUpperCase()}${transfer.error.slice(1)}.` : undefined,
          tone: "error",
          action: { label: "Show", run: () => latest.current.onOpenDevice(transfer.peer, "files") },
        });
      } else if (transfer.state === "declined" && !incoming) {
        toast({ title: `${name} declined ${what}`, tone: "error" });
      }
    });
    return () => {
      offLink();
      offTransfer();
    };
  }, [store, shell, api, toast]);
}

/**
 * The Screen feature's notices, as toasts with their one click: a device that connected over adb
 * without its clipboard worker (Start), the worker started by itself or failing, and a mirror that
 * closed unexpectedly (the user closing its window is not news).
 */
function useScreenNotices(onOpenDevice: (id: string, tab?: DeviceTabId) => void) {
  const { store, screen, screenStore } = useHubContext();
  const toast = useToast();
  const open = useRef(onOpenDevice);
  useEffect(() => {
    open.current = onOpenDevice;
  }, [onOpenDevice]);

  useEffect(
    () =>
      screenStore.onNotice((n) => {
        const name = nameOf(store.getState().paired, n.device_id);
        switch (n.kind) {
          case "worker_offer":
            toast({
              title: `Send copies from ${name} here by themselves?`,
              text: `${name} is connected to this computer. Start its clipboard helper and what you copy there arrives here, until ${name} restarts.`,
              action: {
                label: "Start",
                run: () =>
                  void screen.workerStart(n.device_id).then(
                    (r) => {
                      if (r.outcome === "did_not_start" || r.outcome === "app_not_installed") toast({ title: "It did not start", text: r.message, tone: "error", duration: 9000 });
                    },
                    (err) => toast({ title: "Could not start it", text: errorMessage(err), tone: "error" }),
                  ),
              },
              duration: 15_000,
            });
            break;
          case "worker_started":
            toast({ title: `Copies from ${name} now arrive by themselves` });
            break;
          case "worker_failed":
            toast({ title: `Automatic clipboard from ${name} did not start`, text: n.message, tone: "error", duration: 9000 });
            break;
          case "session_ended":
            toast({
              title: `${name}’s screen closed`,
              text: n.message,
              tone: "error",
              action: { label: "Show", run: () => open.current(n.device_id, "screen") },
              duration: 9000,
            });
            break;
        }
      }),
    [store, screen, screenStore, toast],
  );
}

/** Files waiting for this user's answer (only when automatic accept is off). */
function IncomingTransferPrompt() {
  const { api } = useHubContext();
  const transfers = useHub((s) => s.transfers);
  const paired = useHub((s) => s.paired);
  const fileSettings = useHub((s) => s.fileSettings);
  const [answering, setAnswering] = useState<"accept" | "decline" | null>(null);
  const [error, setError] = useState<string | null>(null);
  const offer: Transfer | undefined = useMemo(
    () =>
      Object.values(transfers)
        .filter((t) => t.direction === "incoming" && t.state === "offered")
        .sort((a, b) => a.started_at - b.started_at)[0],
    [transfers],
  );
  const device = offer ? paired.find((d) => d.id === offer.peer) : undefined;

  const answer = async (accept: boolean) => {
    if (!offer) return;
    setAnswering(accept ? "accept" : "decline");
    setError(null);
    try {
      await (accept ? api.accept_transfer(offer.id) : api.decline_transfer(offer.id));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setAnswering(null);
    }
  };

  const shownItems = offer?.items.slice(0, 4) ?? [];
  const more = offer ? offer.items.length - shownItems.length : 0;
  const name = device?.name ?? "A device";

  return (
    <Dialog
      open={!!offer}
      onCancel={() => {
        if (!answering) void answer(false);
      }}
      labelledBy="offer-title"
      describedBy="offer-text"
      initialFocus="[data-autofocus]"
    >
      {offer ? (
        <>
          <div className="dialog__body incoming">
            <div className="incoming__peer">
              {device ? <DeviceIcon type={device.device_type} className="incoming__icon" /> : null}
              <div>
                <h2 className="dialog__title" id="offer-title">
                  Accept files from {name}?
                </h2>
                <p className="incoming__type num">
                  {offer.items.length === 1 ? "1 file" : `${offer.items.length} files`} · {formatBytes(offer.bytes_total)}
                </p>
              </div>
            </div>
            <ul className="offer-list" id="offer-text">
              {shownItems.map((item, i) => (
                <li key={i} className="offer-list__item">
                  <span className="offer-list__name">{item.name}</span>
                  <span className="offer-list__size num">{formatBytes(item.size)}</span>
                </li>
              ))}
              {more > 0 ? <li className="offer-list__more">and {more} more</li> : null}
            </ul>
            {fileSettings ? (
              <p className="dialog__text">
                Saved to <span className="mono selectable">{fileSettings.receive_dir}</span>
              </p>
            ) : null}
            {error ? (
              <p className="field__error" role="alert">
                {error}
              </p>
            ) : null}
          </div>
          <div className="dialog__actions">
            <Button data-autofocus onClick={() => answer(false)} busy={answering === "decline"} disabled={answering !== null}>
              Decline
            </Button>
            <Button variant="primary" icon={<Check strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => answer(true)} busy={answering === "accept"} disabled={answering !== null}>
              Accept
            </Button>
          </div>
        </>
      ) : null}
    </Dialog>
  );
}

/** Another device is ringing this computer: the shell plays the sound; this offers Stop. */
function RingingPrompt() {
  const { store, shell, api } = useHubContext();
  const ring = useHub((s) => s.incomingRing);
  const paired = useHub((s) => s.paired);
  const device = ring ? paired.find((d) => d.id === ring.from) : undefined;
  const [stopping, setStopping] = useState(false);

  const stop = async () => {
    setStopping(true);
    try {
      await shell.stopLocalRing();
    } catch {
      // The prompt still closes; a sound that will not stop is the shell's to report.
    } finally {
      store.clearIncomingRing();
      setStopping(false);
    }
  };

  return (
    <Dialog open={!!ring} onCancel={() => void stop()} labelledBy="ringing-title" describedBy="ringing-text" initialFocus="[data-autofocus]">
      {ring ? (
        <>
          <div className="dialog__body ringing">
            <BellRing className="ringing__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
            <h2 className="dialog__title" id="ringing-title">
              {device?.name ?? "A device"} is ringing this computer
            </h2>
            <p className="dialog__text" id="ringing-text">
              {api.kind === "mock" ? "In the mock nothing plays; in the app a sound plays until you stop it." : "A sound plays until you stop it here."}
            </p>
          </div>
          <div className="dialog__actions">
            <Button data-autofocus variant="primary" busy={stopping} onClick={stop}>
              Stop ringing
            </Button>
          </div>
        </>
      ) : null}
    </Dialog>
  );
}
