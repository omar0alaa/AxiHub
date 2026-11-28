/**
 * AxiHub couldn't start (desktop-more.md "Problems"): a full page instead of the desk, because nothing else
 * can work. This PC is drawn with its face saying what is true: not connected, AxiHub isn't running.
 */
import { useEffect, useState } from "react";
import type { DeviceType } from "../../api/contract";
import { Device } from "../../tabletop/Device";
import { NO_FACE_DATA } from "../../tabletop/deskDevice";
import { Face } from "../../tabletop/Face";
import { fitK, measure } from "../../tabletop/models";
import { Btn } from "../../ui/controls";
import { Icon } from "../../ui/icons";

export function HubFailPage({ message, kind, onRetry, mock }: { message: string | null; kind: DeviceType; onRetry: () => Promise<void>; mock: boolean }) {
  const [busy, setBusy] = useState(false);
  const pc = { id: "self", self: true, name: "This PC", kind, model: kind === "desktop" ? "desktop-tower" : null, modelName: null, system: null, state: "online" as const, battery: null, network: null, path: null, rtt: null, lastSeen: null, paired: null };
  const [winW, setWinW] = useState(() => window.innerWidth);
  useEffect(() => {
    const on = () => setWinW(window.innerWidth);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  // Beside the card: up to 460 x 260; above it, in one column: inside the window and the 220 px picture.
  const k = winW >= 1100 ? fitK(pc, 460, 260) : fitK(pc, Math.min(460, winW - 64), 150);
  const g = measure(pc, k);
  return (
    <div className="page mp" style={{ position: "absolute", inset: 0 }}>
      <div className="hubfail">
        <div className="pic" aria-hidden="true">
          <div className="minidesk" style={{ height: 70 }} />
          <Device device={pc} k={k} off face={<Face d={pc} data={NO_FACE_DATA} ctx={{ mode: "problem", title: "Not connected", reason: "AxiHub isn’t running" }} glass={{ w: g.screen.w, h: g.screen.h }} />} />
        </div>
        <div className="probcard" role="alert">
          <span className="ico">
            <Icon name="warn" size={22} />
          </span>
          <h1>AxiHub couldn’t start</h1>
          <p>Another app on this PC may be using the connection AxiHub needs, or the firewall is blocking it. Until AxiHub starts, your other devices can’t reach this PC.</p>
          <div className="actrow">
            <Btn
              kind="primary"
              icon="refresh"
              busy={busy}
              onClick={() => {
                setBusy(true);
                void onRetry().finally(() => setBusy(false));
              }}
            >
              Try again
            </Btn>
          </div>
          <details>
            <summary>Details for a bug report</summary>
            <p>{message ?? "No message."}</p>
            {mock ? <p>Mock data: this failure is simulated.</p> : null}
          </details>
        </div>
      </div>
    </div>
  );
}
