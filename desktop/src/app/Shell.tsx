import { FilePlus2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { orderPaired } from "../lib/devices";
import { DEVICE_TAB_IDS, deviceFeatures, dropVerdict, type DeviceTabId, type DropVerdict } from "../lib/features";
import { useHub, useHubContext } from "../state/hub";
import { ICON_STROKE } from "../ui/primitives";
import { useToast } from "../ui/Toasts";
import { DevPanel } from "../views/DevPanel";
import { DevicePage } from "../views/device/DevicePage";
import { useSendFiles } from "../views/device/useSendFiles";
import { IncomingEvents } from "../views/IncomingEvents";
import { LogPage } from "../views/LogPage";
import { MockStrip } from "../views/MockStrip";
import { AddDevicePage } from "../views/pairing/AddDevicePage";
import { IncomingPairingPrompt } from "../views/pairing/IncomingPairingPrompt";
import { Rail } from "../views/Rail";
import { SelfPage } from "../views/SelfPage";
import { SettingsPage } from "../views/SettingsPage";
import { reviewDeviceTab, reviewRoute } from "./review";
import { initialRoute, resolveRoute, SELF_TAB, sameRoute, type Route } from "./route";

/** Files being dragged over the window, and what dropping them now would do. */
interface DragState {
  /** The device under the pointer (a rail tab, or the open page), SELF_TAB, or null. */
  targetId: string | null;
  verdict: DropVerdict | null;
  overPage: boolean;
}

/** The main window once the hub is running: the device rail and the open page. */
export function Shell() {
  const { api, store, shell } = useHubContext();
  const toast = useToast();
  const self = useHub((s) => s.self);
  const paired = useHub((s) => s.paired);
  const ordered = orderPaired(paired);
  const pairedIds = ordered.map((d) => d.id);
  const [requested, setRequested] = useState<Route>(() => reviewRoute(pairedIds) ?? initialRoute(pairedIds));
  const route = resolveRoute(requested, pairedIds);
  const [tabs, setTabs] = useState<Record<string, DeviceTabId>>(() => reviewDeviceTab(requested));
  const [drag, setDrag] = useState<DragState | null>(null);
  const [devAllowed, setDevAllowed] = useState<boolean>(import.meta.env.DEV);
  const scrollRef = useRef<HTMLDivElement>(null);

  // After a reload the core can still have pairing open from the screen that was showing before.
  // Pairing is open only while the Add device page is on screen, so close it unless that is where we start.
  const [startedOnAdd] = useState(() => requested.view === "add");
  useEffect(() => {
    if (!startedOnAdd && store.getState().pairingOpen) void store.setPairingOpen(false).catch(() => {});
  }, [store, startedOnAdd]);

  useEffect(() => {
    let cancelled = false;
    void shell.devToolsAvailable().then((ok) => !cancelled && ok && setDevAllowed(true));
    return () => {
      cancelled = true;
    };
  }, [shell]);

  const navigate = useCallback((next: Route) => {
    setRequested((prev) => (sameRoute(prev, next) ? prev : next));
  }, []);
  const openDevice = useCallback(
    (id: string, tab?: DeviceTabId) => {
      if (tab) setTabs((t) => ({ ...t, [id]: tab }));
      navigate({ view: "device", id });
    },
    [navigate],
  );
  const openSettings = useCallback(() => navigate({ view: "settings" }), [navigate]);
  const { send } = useSendFiles((d) => openDevice(d.id, "files"));

  // Tell the store which device is on screen, so its changes are not flagged as unseen.
  const viewingId = route.view === "device" && route.id !== SELF_TAB ? route.id : null;
  useEffect(() => {
    store.setViewing(viewingId);
  }, [store, viewingId]);

  // Each page starts at the top; so does each view inside a device page.
  const deviceTab = viewingId ? (tabs[viewingId] ?? "overview") : null;
  const routeKey = route.view === "device" ? `device:${route.id}:${deviceTab ?? ""}` : route.view;
  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
  }, [routeKey]);

  // A clicked system notification opens its device.
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void shell
      .onOpenDevice((req) => openDevice(req.device_id, DEVICE_TAB_IDS.find((t) => t === req.tab)))
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [shell, openDevice]);

  // Ctrl+1…9 opens a device tab (1 is this device); Ctrl+, opens settings; Ctrl+Shift+D the platform checks.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      if (e.shiftKey) {
        if (devAllowed && e.key.toLowerCase() === "d") {
          e.preventDefault();
          navigate({ view: "dev" });
        }
        return;
      }
      if (e.key === ",") {
        e.preventDefault();
        navigate({ view: "settings" });
        return;
      }
      const n = Number(e.key);
      if (!Number.isInteger(n) || n < 1 || n > 9) return;
      const ids = [SELF_TAB, ...pairedIds];
      const id = ids[n - 1];
      if (id) {
        e.preventDefault();
        navigate({ view: "device", id });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate, pairedIds, devAllowed]);

  // Files dragged onto the window go to the device under the pointer: a tab in the rail, or the open page.
  const dropContext = useRef({ route, ordered, self, send, toast });
  useEffect(() => {
    dropContext.current = { route, ordered, self, send, toast };
  });
  useEffect(() => {
    let off: (() => void) | undefined;
    let cancelled = false;
    void shell
      .onFileDrop((d) => {
        if (d.type === "leave") {
          setDrag(null);
          return;
        }
        const { route: r, ordered: devices, self: me, send: sendTo, toast: say } = dropContext.current;
        const el = document.elementFromPoint(d.x, d.y);
        const slotId = el?.closest<HTMLElement>("[data-drop-device]")?.dataset.dropDevice ?? null;
        const overPage = !!el?.closest(".main");
        const pageId = r.view === "device" ? r.id : null;
        const targetId = slotId ?? (overPage ? pageId : null);
        const device = targetId && targetId !== SELF_TAB ? devices.find((x) => x.id === targetId) : undefined;
        const verdict = device ? dropVerdict(device, deviceFeatures(me, device)) : null;
        if (d.type === "drop") {
          setDrag(null);
          if (device && verdict?.ok) void sendTo(device, d.paths);
          else if (device && verdict) say({ title: `Not sent to ${device.name}`, text: verdict.message, tone: "error" });
          return;
        }
        setDrag({ targetId, verdict, overPage });
      })
      .then((u) => (cancelled ? u() : (off = u)));
    return () => {
      cancelled = true;
      off?.();
    };
  }, [shell]);

  const device = route.view === "device" && route.id !== SELF_TAB ? ordered.find((d) => d.id === route.id) : undefined;
  const tabId = route.view === "device" ? `tab-${route.id}` : undefined;
  const dropDevice = drag?.targetId && drag.targetId !== SELF_TAB ? ordered.find((d) => d.id === drag.targetId) : undefined;

  return (
    <div className="app" data-mock={api.kind === "mock" || undefined}>
      <Rail route={route} onNavigate={navigate} isMock={api.kind === "mock"} dropTarget={drag ? { id: drag.targetId, ok: !!drag.verdict?.ok } : null} />
      <main className="main">
        <MockStrip />
        <div
          className="page-scroll"
          ref={scrollRef}
          id="page"
          data-view={route.view}
          role={route.view === "device" ? "tabpanel" : undefined}
          aria-labelledby={tabId}
        >
          {route.view === "device" && route.id === SELF_TAB && self ? (
            <SelfPage self={self} onAddDevice={() => navigate({ view: "add" })} onOpenSettings={openSettings} />
          ) : null}
          {device ? (
            <DevicePage
              key={device.id}
              device={device}
              tab={tabs[device.id] ?? "overview"}
              onTab={(t) => setTabs((all) => ({ ...all, [device.id]: t }))}
              onUnpaired={() => navigate({ view: "device", id: SELF_TAB })}
              onOpenSettings={openSettings}
              dropping={!!drag && drag.targetId === device.id}
            />
          ) : null}
          {route.view === "add" ? <AddDevicePage onOpenDevice={openDevice} /> : null}
          {route.view === "settings" ? <SettingsPage onOpenLogs={() => navigate({ view: "logs" })} /> : null}
          {route.view === "logs" ? <LogPage /> : null}
          {route.view === "dev" ? <DevPanel /> : null}
        </div>
        {drag && drag.overPage ? (
          <div className="drop-veil" data-ok={drag.verdict?.ok || undefined} aria-hidden="true">
            <FilePlus2 className="drop-veil__icon" strokeWidth={ICON_STROKE} />
            <p className="drop-veil__title">{dropDevice ? (drag.verdict?.ok ? `Drop to send to ${dropDevice.name}` : `Cannot send to ${dropDevice.name}`) : "Drop on a device to send to it"}</p>
            <p className="drop-veil__text">{dropDevice ? (drag.verdict?.ok ? "Files and folders, any size." : drag.verdict?.message) : "Hold the files over a device's tab in the rail."}</p>
          </div>
        ) : null}
      </main>
      <IncomingPairingPrompt onOpenDevice={openDevice} />
      <IncomingEvents viewingId={viewingId} onOpenDevice={openDevice} />
    </div>
  );
}
