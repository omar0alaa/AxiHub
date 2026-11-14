import { AppWindow, Square } from "lucide-react";
import { useMemo, useState } from "react";
import { errorMessage, type NotificationItem, type PairedDevice } from "../../api/contract";
import { isAndroidDevice, sessionLine } from "../../lib/screen";
import { unavailableReason, type DeviceFeatures } from "../../lib/features";
import { activeTransfers, transfersWith } from "../../lib/transfers";
import type { FeatureArea } from "../../lib/featureAreas";
import { useHub, useHubContext, useScreen } from "../../state/hub";
import { Button, ICON_STROKE } from "../../ui/primitives";
import { Section } from "../../ui/Section";
import { useToast } from "../../ui/Toasts";
import { StatusFacts } from "../StatusFacts";
import { UpcomingAreas } from "../UpcomingAreas";
import { ClipboardSection } from "./ClipboardSection";
import { NotificationRow } from "./NotificationRow";
import { TransferRow } from "./TransferRow";
import type { DeviceTabId } from "../../lib/features";

/** How many active notifications the overview shows before pointing at the Notifications tab. */
const OVERVIEW_ACTIVE = 3;
const EMPTY: NotificationItem[] = [];

/** What is going on with a device now: its active notifications, transfers in progress, the clipboard, its status. */
export function OverviewTab({
  device,
  features,
  upcoming,
  now,
  onTab,
  onOpenSettings,
}: {
  device: PairedDevice;
  features: DeviceFeatures;
  upcoming: FeatureArea[];
  now: number;
  onTab: (tab: DeviceTabId) => void;
  onOpenSettings?: () => void;
}) {
  const active = useHub((s) => s.activeNotifications[device.id] ?? EMPTY);
  const allTransfers = useHub((s) => s.transfers);
  const running = useMemo(() => activeTransfers(transfersWith(Object.values(allTransfers), device.id)), [allTransfers, device.id]);
  const notif = features.notifications;
  const statusOff = device.disabled_capabilities.includes("status");
  const shown = active.slice(0, OVERVIEW_ACTIVE);
  const online = device.state === "online";

  return (
    <>
      {isAndroidDevice(device) ? <ScreenNow device={device} onTab={onTab} /> : null}

      {notif.state === "ready" || notif.state === "off" ? (
        <Section
          title="Notifications"
          aside={
            <button type="button" className="link-button" onClick={() => onTab("notifications")}>
              {notif.state === "ready" ? "History" : "Open"}
            </button>
          }
        >
          {notif.state === "off" ? (
            <p className="note">{unavailableReason(notif, device.name, "Notification sync")} Its history from before is on the Notifications tab.</p>
          ) : active.length === 0 ? (
            <p className="note">Nothing active on {device.name}{online ? " right now" : " when it was last connected"}.</p>
          ) : (
            <>
              <ul className="nlist">
                {shown.map((item) => (
                  <NotificationRow key={item.key} item={item} deviceName={device.name} online={online} mode="active" now={now} />
                ))}
              </ul>
              {active.length > shown.length ? (
                <p className="more-line">
                  <button type="button" className="link-button" onClick={() => onTab("notifications")}>
                    {active.length - shown.length} more active
                  </button>
                </p>
              ) : null}
            </>
          )}
        </Section>
      ) : null}

      {running.length > 0 ? (
        <Section
          title="In progress"
          aside={
            <button type="button" className="link-button" onClick={() => onTab("files")}>
              All transfers
            </button>
          }
        >
          <ul className="tlist">
            {running.map((t) => (
              <TransferRow key={t.id} transfer={t} peerName={device.name} />
            ))}
          </ul>
        </Section>
      ) : null}

      <ClipboardSection device={device} availability={features.clipboard} now={now} onOpenScreen={() => onTab("screen")} onOpenSettings={onOpenSettings} />

      <Section title="Status">
        {statusOff ? (
          <p className="note">You switched off status for this device, so neither side shares battery or network any more. Turn it back on under Details.</p>
        ) : !device.status ? (
          <p className="note">No status yet. {device.name} sends it once it connects.</p>
        ) : (
          <StatusFacts status={device.status} now={now} staleNote={device.state !== "online" ? "Last known values; the device is not connected." : undefined} />
        )}
      </Section>

      <UpcomingAreas areas={upcoming} target={{ device_type: device.device_type, platform: device.platform }} />
    </>
  );
}

/** While the device's screen is open: one line and its two actions, so it can be stopped from here. */
function ScreenNow({ device, onTab }: { device: PairedDevice; onTab: (tab: DeviceTabId) => void }) {
  const { screen } = useHubContext();
  const toast = useToast();
  const session = useScreen((s) => s.snapshot?.devices[device.id]?.session ?? null);
  const [busy, setBusy] = useState<string | null>(null);
  if (!session || session.phase === "ended") return null;
  const act = async (key: string, fn: () => Promise<void>) => {
    setBusy(key);
    try {
      await fn();
    } catch (err) {
      toast({ title: "Could not do that", text: errorMessage(err), tone: "error" });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Section
      title="Screen"
      aside={
        <button type="button" className="link-button" onClick={() => onTab("screen")}>
          Options
        </button>
      }
    >
      <div className="setting">
        <div className="setting__text">
          <span className="setting__title">{device.name}&rsquo;s screen is open</span>
          <span className="setting__desc">{sessionLine(session)}</span>
        </div>
        <div className="setting__control setting__control--row">
          <Button size="sm" icon={<AppWindow strokeWidth={ICON_STROKE} aria-hidden="true" />} disabled={!session.window_open} busy={busy === "show"} onClick={() => act("show", () => screen.showWindow(device.id))}>
            Show window
          </Button>
          <Button size="sm" icon={<Square strokeWidth={ICON_STROKE} aria-hidden="true" />} busy={busy === "stop"} onClick={() => act("stop", () => screen.stop(device.id))}>
            Stop
          </Button>
        </div>
      </div>
    </Section>
  );
}
