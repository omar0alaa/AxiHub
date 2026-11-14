import { RotateCw } from "lucide-react";
import { useEffect } from "react";
import { inTauriShell } from "../api/select";
import { useHub, useHubContext } from "../state/hub";
import { Button, ICON_STROKE, Mark } from "../ui/primitives";
import { ToastProvider } from "../ui/Toasts";
import { Shell } from "./Shell";

export function App() {
  const { store, api } = useHubContext();
  const phase = useHub((s) => s.phase);
  const startError = useHub((s) => s.startError);

  // The native window title says when the data is simulated, too.
  useEffect(() => {
    const title = api.kind === "mock" ? "AxiHub (mock data)" : "AxiHub";
    document.title = title;
    if (!inTauriShell()) return;
    void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => getCurrentWindow().setTitle(title)).catch(() => {});
  }, [api.kind]);

  if (phase !== "ready") {
    return (
      <div className="start" role={phase === "failed" ? "alert" : "status"}>
        <div className="start__mark">
          <Mark size={44} lit={phase === "starting"} />
        </div>
        {phase === "starting" ? (
          <>
            <p className="start__title">Starting the hub</p>
            <p className="start__text">Loading this device&rsquo;s identity and the devices it trusts.</p>
          </>
        ) : (
          <>
            <p className="start__title">The hub did not start</p>
            <p className="start__text">{startError}</p>
            <Button variant="primary" icon={<RotateCw strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => void store.start()}>
              Try again
            </Button>
          </>
        )}
        {api.kind === "mock" ? (
          <p className="start__mock">
            <strong>Mock data.</strong> {phase === "failed" ? "This failure is simulated." : "This start-up is simulated."}
          </p>
        ) : null}
      </div>
    );
  }

  return (
    <ToastProvider>
      <Shell />
    </ToastProvider>
  );
}
