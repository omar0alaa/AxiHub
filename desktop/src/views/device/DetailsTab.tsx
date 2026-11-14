import { Activity, Unlink } from "lucide-react";
import { useEffect, useState } from "react";
import { errorMessage, type PairedDevice, type PingResult } from "../../api/contract";
import { stateLabel } from "../../lib/devices";
import { describeCapability } from "../../lib/featureAreas";
import { formatDate, formatDeviceId, formatRelative, formatRtt, pathLabel } from "../../lib/format";
import { useApi } from "../../state/hub";
import { Dialog } from "../../ui/Dialog";
import { Button, ICON_STROKE, Switch } from "../../ui/primitives";
import { CopyButton, Fact, Section } from "../../ui/Section";
import { useToast } from "../../ui/Toasts";

type PingView = { kind: "result"; result: PingResult } | { kind: "error"; message: string };

/** The device itself: its connection (with Ping), what it offers and what is switched on, and pairing. */
export function DetailsTab({ device, now, onUnpaired }: { device: PairedDevice; now: number; onUnpaired: () => void }) {
  const api = useApi();
  const toast = useToast();
  const [pinging, setPinging] = useState(false);
  const [ping, setPing] = useState<PingView | null>(null);
  const [confirmUnpair, setConfirmUnpair] = useState(false);
  const [unpairing, setUnpairing] = useState(false);
  const [pendingCap, setPendingCap] = useState<string | null>(null);

  // A ping result is news for a short while, then it fades back into the facts.
  useEffect(() => {
    if (!ping) return;
    const t = setTimeout(() => setPing(null), 8000);
    return () => clearTimeout(t);
  }, [ping]);

  const doPing = async () => {
    setPinging(true);
    try {
      setPing({ kind: "result", result: await api.ping(device.id) });
    } catch (err) {
      setPing({ kind: "error", message: errorMessage(err) });
    } finally {
      setPinging(false);
    }
  };

  const doUnpair = async () => {
    setUnpairing(true);
    try {
      await api.unpair(device.id);
      setConfirmUnpair(false);
      toast({ title: `Unpaired ${device.name}` });
      onUnpaired();
    } catch (err) {
      toast({ title: "Could not unpair", text: errorMessage(err), tone: "error" });
    } finally {
      setUnpairing(false);
    }
  };

  const toggleCapability = async (capId: string, enabled: boolean) => {
    setPendingCap(capId);
    try {
      await api.set_capability_enabled(device.id, capId, enabled);
    } catch (err) {
      toast({ title: "Could not change that", text: errorMessage(err), tone: "error" });
    } finally {
      setPendingCap(null);
    }
  };

  const canPing = device.state === "online";

  return (
    <>
      <Section
        title="Connection"
        aside={
          <Button
            size="sm"
            onClick={doPing}
            busy={pinging}
            disabled={!canPing}
            icon={<Activity strokeWidth={ICON_STROKE} aria-hidden="true" />}
            title={canPing ? "Measure the round trip to this device" : `Ping works while ${device.name} is online`}
          >
            Ping
          </Button>
        }
      >
        <p className="ping-note num" role="status" data-tone={ping?.kind === "error" ? "error" : undefined}>
          {ping?.kind === "result"
            ? `Answered in ${formatRtt(ping.result.rtt_ms)} over a ${ping.result.path === "direct" ? "direct" : "relayed"} path.`
            : ping?.kind === "error"
              ? ping.message
              : ""}
        </p>
        <dl className="facts">
          <Fact label="State">{stateLabel(device.state)}</Fact>
          <Fact
            label="Path"
            detail={
              device.path === "direct"
                ? "Straight to the device, on this network or across the internet."
                : device.path === "relay"
                  ? "Through an encrypted relay. Still end-to-end encrypted, usually slower."
                  : undefined
            }
          >
            {device.path ? pathLabel(device.path) : <span className="muted">Not connected</span>}
          </Fact>
          <Fact label="Latency">{device.rtt_ms !== null && device.state === "online" ? <span className="num">{formatRtt(device.rtt_ms)}</span> : <span className="muted">Not measured</span>}</Fact>
          <Fact label="Last seen">
            {device.state === "online" ? "Now" : device.last_seen !== null ? <span className="num">{formatRelative(device.last_seen, now)}</span> : <span className="muted">Never connected</span>}
          </Fact>
        </dl>
      </Section>

      <Section title="Capabilities">
        {device.capabilities.length === 0 ? (
          <p className="note">{device.name} tells this device what it can do when it first connects. Nothing has arrived yet.</p>
        ) : (
          <ul className="cap-list">
            {device.capabilities.map((cap) => {
              const info = describeCapability(cap.id);
              const enabled = !device.disabled_capabilities.includes(cap.id);
              const descId = `cap-${cap.id}-desc`;
              return (
                <li key={cap.id} className="cap">
                  <div className="cap__text">
                    <span className="cap__title">{info.title}</span>
                    <span className="cap__desc" id={descId}>
                      {info.description}
                    </span>
                  </div>
                  <Switch
                    checked={enabled}
                    label={`${info.title} for ${device.name}`}
                    describedBy={descId}
                    disabled={pendingCap === cap.id}
                    onChange={(next) => toggleCapability(cap.id, next)}
                  />
                </li>
              );
            })}
          </ul>
        )}
      </Section>

      <Section title="Pairing">
        <dl className="facts">
          <Fact label="Paired">
            <span className="num">{formatDate(device.paired_at, now)}</span>
          </Fact>
          <Fact label="Device ID">
            <span className="id-row">
              <span className="mono selectable id-text" title={device.id}>
                {formatDeviceId(device.id, "full")}
              </span>
              <CopyButton text={device.id} label="Device ID" />
            </span>
          </Fact>
        </dl>
        <div className="danger-row">
          <div>
            <p className="danger-row__title">Unpair {device.name}</p>
            <p className="danger-row__text">The two devices stop trusting each other. To use it again, pair it again.</p>
          </div>
          <Button variant="danger-quiet" icon={<Unlink strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={() => setConfirmUnpair(true)}>
            Unpair…
          </Button>
        </div>
      </Section>

      <Dialog open={confirmUnpair} onCancel={() => !unpairing && setConfirmUnpair(false)} labelledBy="unpair-title" describedBy="unpair-text" initialFocus="[data-autofocus]">
        <div className="dialog__body">
          <h2 className="dialog__title" id="unpair-title">
            Unpair {device.name}?
          </h2>
          <p className="dialog__text" id="unpair-text">
            {device.name} will no longer connect to this device.{" "}
            {device.state === "online" ? "It is online, so it is told right away." : "It is told the next time it is reachable."} To use it with AxiHub again, you
            will need to pair it again.
          </p>
        </div>
        <div className="dialog__actions">
          <Button data-autofocus onClick={() => setConfirmUnpair(false)} disabled={unpairing}>
            Keep paired
          </Button>
          <Button variant="danger" busy={unpairing} onClick={doUnpair}>
            Unpair
          </Button>
        </div>
      </Dialog>
    </>
  );
}
