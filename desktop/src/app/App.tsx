/**
 * The main window: the start screen while the hub starts, the full-page problem if it could not, and
 * otherwise the top bar and the current view on one surface (the wall and the desk), with what arrives from
 * other devices on top.
 */
import { useEffect, useMemo, useState } from "react";
import { inTauriShell } from "../api/select";
import { useLiveStore, useInPagePopouts } from "../live/context";
import { useHub, useHubContext } from "../state/hub";
import { useDesk } from "../tabletop/useDesk";
import { IBtn } from "../ui/controls";
import { Icon, Mark } from "../ui/icons";
import { ToastProvider } from "../ui/Toasts";
import { ActivityPage } from "../views/activity/Activity";
import { AppModesPage } from "../views/appmodes/AppModes";
import { DevicePage, PaperSwitcher } from "../views/device/DevicePage";
import { DevPanel } from "../views/DevPanel";
import { FirstRunPage } from "../views/firstrun/FirstRun";
import { HistoryPage } from "../views/history/History";
import { HomePage } from "../views/home/Home";
import { Incoming } from "../views/Incoming";
import { MessageToasts } from "../views/MessageToasts";
import { CallWindowLayer } from "../views/calls/CallWindowLayer";
import { CloseDialog } from "../views/CloseDialog";
import { CopyToasts } from "../views/device/papers/CopyToasts";
import { MockMenu } from "../views/MockMenu";
import { PairPage } from "../views/pair/Pair";
import { PopoutLayer } from "../views/popout/PopoutLayer";
import { ErrorsPage } from "../views/problems/Errors";
import { HubFailPage } from "../views/problems/HubFail";
import { SettingsPage } from "../views/settings/Settings";
import { TransfersPage } from "../views/transfers/Transfers";
import { useActivityRecorder } from "./activity";
import { useRateTracker } from "./rates";
import { DropProvider } from "./drop";
import { NavProvider, PageHost, useNav } from "./nav";
import { reviewRoute } from "./review";
import { registerReviewNavigator } from "./review3";
import { resolveRoute, routeKey, type Route } from "./route";

export function App() {
  const { store, api } = useHubContext();
  const phase = useHub((s) => s.phase);
  const startError = useHub((s) => s.startError);
  const self = useHub((s) => s.self);

  useEffect(() => {
    const title = api.kind === "mock" ? "AxiHub (mock data)" : "AxiHub";
    document.title = title;
    if (!inTauriShell()) return;
    void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().setTitle(title)).catch(() => {});
  }, [api.kind]);

  if (phase === "failed") return <HubFailPage message={startError} kind={self?.device_type ?? "desktop"} onRetry={() => store.start()} mock={api.kind === "mock"} />;
  if (phase !== "ready")
    return (
      <div className="start" role="status">
        <span className="start-mark pulse">
          <Mark size={44} />
        </span>
        <h1>Starting AxiHub</h1>
        <p>Loading this PC’s identity and the devices it trusts.</p>
        {api.kind === "mock" ? <p className="meta">Mock data: this start-up is simulated.</p> : null}
      </div>
    );
  return (
    <ToastProvider>
      <NavProvider initial={reviewRoute() ?? { view: "home" }}>
        <Main />
      </NavProvider>
    </ToastProvider>
  );
}

function Main() {
  const { api, store, shell } = useHubContext();
  const live = useLiveStore();
  const { host: inPage } = useInPagePopouts();
  const { route, go, back } = useNav();
  const desk = useDesk();
  const paired = useHub((s) => s.paired);
  const transfers = useHub((s) => s.transfers);
  const pairedIds = useMemo(() => paired.map((d) => d.id), [paired]);
  const r = resolveRoute(route, pairedIds);
  const [devAllowed, setDevAllowed] = useState<boolean>(import.meta.env.DEV);

  useActivityRecorder(store, live);
  useRateTracker(store);
  useEffect(() => {
    if (api.kind === "mock") registerReviewNavigator(go);
    // Development builds only (the dev server, or a build with --mode development; never a release):
    // end-to-end checks drive navigation through DevTools.
    if (import.meta.env.MODE === "development") (window as unknown as { __axihubGo?: typeof go }).__axihubGo = go;
  }, [api.kind, go]);

  // A device that was unpaired while its page showed: back to the desk.
  useEffect(() => {
    if (routeKey(r) !== routeKey(route)) go(r, { transition: "none" });
  }, [r, route, go]);

  // A pop-out window's "Back into AxiHub": open the device's page, where the session resumes.
  useEffect(() => {
    void live.attach((id) => go({ view: "device", id }));
    return () => live.detach();
  }, [live, go]);

  useEffect(() => {
    let off = false;
    void shell.devToolsAvailable().then((ok) => !off && ok && setDevAllowed(true));
    return () => {
      off = true;
    };
  }, [shell]);

  // A clicked system notification opens its device; a text's (or the call window's Open) opens the paper.
  useEffect(() => {
    let off: (() => void) | undefined;
    let offPaper: (() => void) | undefined;
    let cancelled = false;
    void shell.onOpenDevice((req) => go({ view: "device", id: req.device_id })).then((u) => (cancelled ? u() : (off = u)));
    void shell.onOpenPaper((req) => go({ view: "device", id: req.device_id, paper: req.paper, thread: req.thread ?? undefined })).then((u) => (cancelled ? u() : (offPaper = u)));
    return () => {
      cancelled = true;
      off?.();
      offPaper?.();
    };
  }, [shell, go]);

  // Keyboard: Escape goes back (never while a dialog, a menu, a field or the live screen has it);
  // Ctrl+, opens Settings; Ctrl+Shift+D the platform checks (debug builds).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if ((e.ctrlKey || e.metaKey) && !e.altKey) {
        if (e.key === ",") {
          e.preventDefault();
          go({ view: "settings" });
        } else if (e.shiftKey && devAllowed && e.key.toLowerCase() === "d") {
          e.preventDefault();
          go({ view: "dev" });
        }
        return;
      }
      if (e.key !== "Escape") return;
      if (document.querySelector(".scrim, .menu")) return;
      const a = document.activeElement as HTMLElement | null;
      if (a && (a.tagName === "CANVAS" || a.tagName === "INPUT" || a.tagName === "TEXTAREA")) return;
      if (route.view !== "home") back();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [route.view, back, devAllowed, go]);

  const active = useMemo(() => Object.values(transfers).filter((t) => t.state === "transferring" || t.state === "offered").length, [transfers]);
  const firstRun = paired.length === 0;
  const onDevice = r.view === "device" && r.id !== "self" && !r.id.startsWith("adb:");

  return (
    <DropProvider desk={desk}>
      <div className={`axapp${onDevice ? " has-papers" : ""}`} data-mock={api.kind === "mock" || undefined}>
        <header className="topbar">
          <button className="brand" type="button" aria-label="AxiHub, your devices" onClick={() => go({ view: "home" })}>
            <Mark size={24} />
            <span>AxiHub</span>
          </button>
          {onDevice ? <PaperSwitcher id={r.id} paper={r.paper} /> : null}
          <button className="ibtn" type="button" data-act="transfers" aria-label={active ? `Transfers, ${active} in progress` : "Transfers"} title="Transfers" aria-current={route.view === "transfers" ? "page" : undefined} onClick={() => go({ view: "transfers" })}>
            <Icon name="xfer" />
            {active ? (
              <span className="count" aria-hidden="true">
                {active}
              </span>
            ) : null}
          </button>
          <IBtn icon="log" label="Activity" aria-current={route.view === "log" ? "page" : undefined} onClick={() => go({ view: "log" })} />
          <IBtn icon="gear" label="Settings" aria-current={route.view === "settings" ? "page" : undefined} onClick={() => go({ view: "settings" })} />
          {api.kind === "mock" ? <MockMenu /> : null}
        </header>
        <PageHost>
          <View key={routeKey(r)} route={r} firstRun={firstRun} />
        </PageHost>
        <Incoming />
        <MessageToasts />
        <CallWindowLayer />
        <CloseDialog />
        <CopyToasts />
        {inPage ? <PopoutLayer /> : null}
      </div>
    </DropProvider>
  );
}

function View({ route, firstRun }: { route: Route; firstRun: boolean }) {
  switch (route.view) {
    case "home":
      return firstRun ? <FirstRunPage /> : <HomePage />;
    case "device":
      return <DevicePage id={route.id} reply={route.reply} kind={route.kind} paper={route.paper} thread={route.thread} compose={route.compose} />;
    case "history":
      return <HistoryPage id={route.id} />;
    case "pair":
      return <PairPage />;
    case "settings":
      return <SettingsPage sec={route.sec} />;
    case "log":
      return <ActivityPage />;
    case "transfers":
      return <TransfersPage />;
    case "appmodes":
      return <AppModesPage id={route.id} from={route.from} />;
    case "errors":
      return <ErrorsPage />;
    case "dev":
      return <DevPanel />;
  }
}

