import { BellRing, BellOff, Link2, Upload } from "lucide-react";
import { useMemo, useState } from "react";
import { errorMessage, PHASE2_CAPABILITIES, type PairedDevice } from "../../api/contract";
import { connectionDetail, stateLabel } from "../../lib/devices";
import { upcomingAreas } from "../../lib/featureAreas";
import { deviceFeatures, deviceTabs, selfSupports, type DeviceTabId } from "../../lib/features";
import { deviceKindLine } from "../../lib/format";
import { isAndroidDevice } from "../../lib/screen";
import { useNow } from "../../lib/useNow";
import { useHub, useHubContext } from "../../state/hub";
import { PageTabs, type PageTab } from "../../ui/PageTabs";
import { Button, DeviceIcon, ICON_STROKE, Lamp } from "../../ui/primitives";
import { useToast } from "../../ui/Toasts";
import { DetailsTab } from "./DetailsTab";
import { FilesTab } from "./FilesTab";
import { NotificationsTab } from "./NotificationsTab";
import { OverviewTab } from "./OverviewTab";
import { ScreenTab } from "./ScreenTab";
import { SendLinkDialog } from "./SendLinkDialog";
import { useSendFiles } from "./useSendFiles";

const TAB_LABELS: Record<DeviceTabId, string> = {
  overview: "Overview",
  screen: "Screen",
  notifications: "Notifications",
  files: "Files",
  details: "Details",
};

/**
 * A paired device's page. A fixed head (icon, name, kind, the small actions: send files, send a
 * link, ring), the lamp-led state line, then the page's views as tabs: Overview, Screen (Android
 * devices), Notifications, Files and Details. A view appears only when it can hold something for
 * this device.
 */
export function DevicePage({
  device,
  tab,
  onTab,
  onUnpaired,
  onOpenSettings,
  dropping,
}: {
  device: PairedDevice;
  tab: DeviceTabId;
  onTab: (tab: DeviceTabId) => void;
  onUnpaired: () => void;
  onOpenSettings: () => void;
  /** Files are being dragged over the window toward this page. */
  dropping: boolean;
}) {
  const { api } = useHubContext();
  const toast = useToast();
  const now = useNow(5000);
  const self = useHub((s) => s.self);
  const activeCount = useHub((s) => s.activeNotifications[device.id]?.length ?? 0);
  const ringing = useHub((s) => device.id in s.ringing);
  const [linkOpen, setLinkOpen] = useState(false);
  const [ringBusy, setRingBusy] = useState(false);
  const { choose } = useSendFiles(() => onTab("files"));

  const features = useMemo(() => deviceFeatures(self, device), [self, device]);
  const android = isAndroidDevice(device);
  const tabs = deviceTabs(features, { android });
  const current = tabs.includes(tab) ? tab : "overview";
  const supported = useMemo(() => new Set<string>(["status", ...PHASE2_CAPABILITIES.filter((c) => selfSupports(self, c))]), [self]);
  const upcoming = upcomingAreas({ device_type: device.device_type, platform: device.platform }, supported);
  const online = device.state === "online";

  // Whether it rings comes from the core (`ring_state_changed`): it says so when the request went out,
  // when the device was silenced there, and when the connection was lost.
  const ring = async () => {
    setRingBusy(true);
    try {
      if (ringing) await api.stop_ring(device.id);
      else await api.ring(device.id);
    } catch (err) {
      toast({ title: ringing ? "Could not stop the ringing" : `Could not ring ${device.name}`, text: errorMessage(err), tone: "error" });
    } finally {
      setRingBusy(false);
    }
  };

  const offlineTitle = `Works while ${device.name} is online`;
  const pageTabs: PageTab<DeviceTabId>[] = tabs.map((id) => ({ id, label: TAB_LABELS[id], count: id === "notifications" ? activeCount : undefined }));
  const panelId = `device-${device.id.slice(0, 8)}`;

  return (
    <article className="page device-page" aria-labelledby="device-title">
      <header className="device-head">
        <DeviceIcon type={device.device_type} className="device-head__icon" />
        <div className="device-head__titles">
          <h1 className="device-head__name" id="device-title">
            {device.name}
          </h1>
          <p className="device-head__kind">{deviceKindLine(device.device_type, device.platform)}</p>
        </div>
        <div className="device-head__actions">
          {features.files.state === "ready" ? (
            <Button icon={<Upload strokeWidth={ICON_STROKE} aria-hidden="true" />} disabled={!online} title={online ? `Send files to ${device.name}` : offlineTitle} onClick={() => choose(device)}>
              Send files…
            </Button>
          ) : null}
          {features.link.state === "ready" ? (
            <Button icon={<Link2 strokeWidth={ICON_STROKE} aria-hidden="true" />} disabled={!online} title={online ? `Send a link to ${device.name}` : offlineTitle} onClick={() => setLinkOpen(true)}>
              Send link…
            </Button>
          ) : null}
          {features.ring.state === "ready" ? (
            <Button
              variant={ringing ? "primary" : "default"}
              icon={ringing ? <BellOff strokeWidth={ICON_STROKE} aria-hidden="true" /> : <BellRing strokeWidth={ICON_STROKE} aria-hidden="true" />}
              busy={ringBusy}
              disabled={!online && !ringing}
              title={ringing ? `Stop ringing ${device.name}` : online ? `Play a loud sound on ${device.name} until someone stops it` : offlineTitle}
              onClick={ring}
            >
              {ringing ? "Stop ringing" : "Ring"}
            </Button>
          ) : null}
        </div>
      </header>

      <div className="state-line" data-state={device.state}>
        <Lamp state={device.state} large label={false} />
        <span className="state-line__state">{stateLabel(device.state)}</span>
        <span className="state-line__detail num">{device.state === "connecting" ? "Trying every route it might be reachable on" : connectionDetail(device, now)}</span>
      </div>
      <p className="ping-note" role="status">
        {ringing ? `${device.name} is ringing. It rings until someone stops it there, or you stop it here.` : ""}
      </p>

      <PageTabs tabs={pageTabs} value={current} onChange={onTab} label={`${device.name}`} idPrefix={panelId} />

      <div className="device-panel" id={`${panelId}-panel`} role="tabpanel" aria-labelledby={`${panelId}-tab-${current}`}>
        {current === "overview" ? <OverviewTab device={device} features={features} upcoming={upcoming} now={now} onTab={onTab} onOpenSettings={onOpenSettings} /> : null}
        {current === "screen" ? <ScreenTab device={device} onOpenSettings={onOpenSettings} /> : null}
        {current === "notifications" ? <NotificationsTab device={device} availability={features.notifications} now={now} onOpenSettings={onOpenSettings} /> : null}
        {current === "files" ? <FilesTab device={device} features={features} now={now} dropping={dropping} onChooseFiles={() => choose(device)} onOpenSettings={onOpenSettings} /> : null}
        {current === "details" ? <DetailsTab device={device} now={now} onUnpaired={onUnpaired} /> : null}
      </div>

      {features.link.state === "ready" ? <SendLinkDialog device={device} open={linkOpen} onClose={() => setLinkOpen(false)} /> : null}
    </article>
  );
}
