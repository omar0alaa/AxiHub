import type { DeviceStatus } from "../api/contract";
import { batteryView, formatRelative, networkLabel } from "../lib/format";
import { Fact } from "../ui/Section";

/**
 * Battery, network and when they were reported: the Status section's rows. Shared by a
 * paired device's page and this device's own page.
 */
export function StatusFacts({ status, now, staleNote }: { status: DeviceStatus; now: number; /** Shown under "Reported" when the values are the last known ones. */ staleNote?: string }) {
  const battery = batteryView(status);
  const network = networkLabel(status.network);
  return (
    <dl className="facts">
      <Fact label="Battery" detail={battery?.label}>
        {battery ? (
          <span className="battery" data-level={battery.level}>
            <span className="battery__value num">{battery.percent}%</span>
            <span className="battery__meter" aria-hidden="true">
              <span className="battery__fill" style={{ transform: `scaleX(${battery.percent / 100})` }} />
            </span>
          </span>
        ) : (
          <span className="muted">No battery</span>
        )}
      </Fact>
      <Fact label="Network">{network ?? <span className="muted">Unknown</span>}</Fact>
      <Fact label="Reported">
        <span className="num">{formatRelative(status.updated_at, now)}</span>
        {staleNote ? <span className="fact__detail">{staleNote}</span> : null}
      </Fact>
    </dl>
  );
}
