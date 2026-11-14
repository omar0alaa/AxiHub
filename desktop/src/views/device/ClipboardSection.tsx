import { ClipboardPaste, Play, Square } from "lucide-react";
import { useState } from "react";
import { errorMessage, type PairedDevice } from "../../api/contract";
import { unavailableReason, type Availability } from "../../lib/features";
import { formatRelative } from "../../lib/format";
import { autoClipboard, isAndroidDevice } from "../../lib/screen";
import { formatBytes } from "../../lib/transfers";
import { useHub, useHubContext, useScreen } from "../../state/hub";
import { Button, ICON_STROKE, Switch } from "../../ui/primitives";
import { Fact, Section } from "../../ui/Section";
import { useToast } from "../../ui/Toasts";

/**
 * Clipboard sync with one device: its switch, what was synced last (in either direction, from any
 * device), and sending this computer's clipboard now. For an Android device also whether copies made
 * there arrive by themselves (its clipboard worker), with Start and Stop.
 */
export function ClipboardSection({
  device,
  availability,
  now,
  onOpenScreen,
  onOpenSettings,
}: {
  device: PairedDevice;
  availability: Availability;
  now: number;
  onOpenScreen?: () => void;
  onOpenSettings?: () => void;
}) {
  const { api, store } = useHubContext();
  const toast = useToast();
  const last = useHub((s) => s.lastClipboard);
  const self = useHub((s) => s.self);
  const paired = useHub((s) => s.paired);
  const [switching, setSwitching] = useState(false);
  const [sending, setSending] = useState(false);
  const on = availability.state === "ready";
  const online = device.state === "online";

  if (availability.state === "no_core") return null;

  const setEnabled = async (enabled: boolean) => {
    setSwitching(true);
    try {
      await api.set_capability_enabled(device.id, "clipboard", enabled);
    } catch (err) {
      toast({ title: "Could not change that", text: errorMessage(err), tone: "error" });
    } finally {
      setSwitching(false);
    }
  };

  const send = async () => {
    setSending(true);
    try {
      await api.send_clipboard(device.id);
      await store.refreshLastClipboard().catch(() => {});
      toast({ title: `Sent your clipboard to ${device.name}` });
    } catch (err) {
      toast({ title: "Could not send the clipboard", text: errorMessage(err), tone: "error" });
    } finally {
      setSending(false);
    }
  };

  const origin = !last ? null : last.origin === self?.id ? "This computer" : (paired.find((d) => d.id === last.origin)?.name ?? "Another device");
  const reason = unavailableReason(availability, device.name, "Clipboard sync");

  return (
    <Section title="Clipboard">
      {availability.state === "no_peer" ? (
        isAndroidDevice(device) ? (
          <AutoClipboardRow device={device} availability={availability} onOpenScreen={onOpenScreen} onOpenSettings={onOpenSettings} />
        ) : (
          <p className="note">{reason}</p>
        )
      ) : (
        <>
          <div className="setting">
            <div className="setting__text">
              <span className="setting__title">Sync with {device.name}</span>
              <span className="setting__desc" id={`clip-${device.id}-desc`}>
                Copy on either device, paste on the other.
              </span>
            </div>
            <div className="setting__control">
              <Switch checked={on} disabled={switching} label={`Clipboard sync with ${device.name}`} describedBy={`clip-${device.id}-desc`} onChange={setEnabled} />
            </div>
          </div>
          {isAndroidDevice(device) ? <AutoClipboardRow device={device} availability={availability} onOpenScreen={onOpenScreen} onOpenSettings={onOpenSettings} /> : null}
          <dl className="facts">
            <Fact
              label="Last synced"
              detail={last && origin ? <span className="num">{`From ${origin} · ${formatRelative(last.time, now)}`}</span> : undefined}
            >
              {!last ? (
                <span className="muted">Nothing yet</span>
              ) : last.kind === "text" ? (
                <span className="clip-text selectable">{last.text}</span>
              ) : (
                <span>
                  Image <span className="muted num">· {last.mime.replace("image/", "").toUpperCase()} · {formatBytes(last.size)}</span>
                </span>
              )}
            </Fact>
          </dl>
          <div className="row-actions">
            <Button
              icon={<ClipboardPaste strokeWidth={ICON_STROKE} aria-hidden="true" />}
              busy={sending}
              disabled={!on || !online}
              title={!on ? reason ?? undefined : online ? undefined : `Works while ${device.name} is online`}
              onClick={send}
            >
              Send my clipboard now
            </Button>
            {!online && on ? <span className="row-actions__note">Works while {device.name} is online.</span> : null}
          </div>
        </>
      )}
    </Section>
  );
}

/**
 * Whether copies made on an Android device reach this computer by themselves. Android lets only the
 * app on screen read the clipboard, so a small helper (the clipboard worker) has to run on the device
 * as the debugging shell: this computer starts it over a cable or wireless debugging, and it stops
 * when the device restarts.
 */
function AutoClipboardRow({
  device,
  availability,
  onOpenScreen,
  onOpenSettings,
}: {
  device: PairedDevice;
  availability: Availability;
  onOpenScreen?: () => void;
  onOpenSettings?: () => void;
}) {
  const { screen } = useHubContext();
  const toast = useToast();
  const snapshot = useScreen((s) => s.snapshot);
  const [busy, setBusy] = useState(false);
  const autostart = snapshot?.settings.worker_autostart ?? false;
  const view = autoClipboard(device, availability, snapshot, autostart);
  const reachable = snapshot?.devices[device.id]?.readiness.state === "ready";

  const act = async () => {
    setBusy(true);
    try {
      if (view.action === "start") {
        const r = await screen.workerStart(device.id);
        if (r.outcome === "app_not_installed" || r.outcome === "did_not_start") toast({ title: "It did not start", text: r.message, tone: "error", duration: 9000 });
      } else if (view.action === "stop") {
        await screen.workerStop(device.id);
      }
    } catch (err) {
      toast({ title: view.action === "start" ? "Could not start it" : "Could not stop it", text: errorMessage(err), tone: "error" });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="setting auto-clip" data-state={view.state}>
      <div className="setting__text">
        <span className="setting__title">Copies from {device.name} arrive by themselves</span>
        <span className="setting__desc" id={`autoclip-${device.id}`}>
          {view.state === "unknown" ? "Checking…" : view.text}{" "}
          {!reachable && view.state === "cannot" && onOpenScreen && snapshot?.tools.state === "ready" ? (
            <button type="button" className="link-button" onClick={onOpenScreen}>
              How to connect it
            </button>
          ) : null}
          {!reachable && view.state === "cannot" && onOpenScreen && snapshot && snapshot.tools.state !== "ready" ? (
            <button type="button" className="link-button" onClick={onOpenScreen}>
              Get the screen tools
            </button>
          ) : null}
          {view.action === "start" && !autostart && onOpenSettings ? (
            <>
              {" "}
              <button type="button" className="link-button" onClick={onOpenSettings}>
                Start it by itself every time
              </button>
            </>
          ) : null}
        </span>
      </div>
      <div className="setting__control">
        {view.action ? (
          <Button
            size="sm"
            variant={view.action === "start" ? "primary" : "default"}
            icon={view.action === "start" ? <Play strokeWidth={ICON_STROKE} aria-hidden="true" /> : <Square strokeWidth={ICON_STROKE} aria-hidden="true" />}
            busy={busy}
            aria-describedby={`autoclip-${device.id}`}
            onClick={act}
          >
            {view.action === "start" ? "Start" : "Stop"}
          </Button>
        ) : null}
      </div>
    </div>
  );
}
