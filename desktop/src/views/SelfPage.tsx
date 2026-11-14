import { Pencil, Plus } from "lucide-react";
import type { SelfInfo } from "../api/contract";
import { onlineCount } from "../lib/devices";
import { describeCapability, describeOwnCapability } from "../lib/featureAreas";
import { deviceKindLine, formatDeviceId } from "../lib/format";
import { useNow } from "../lib/useNow";
import { useHub } from "../state/hub";
import { Button, DeviceIcon, ICON_STROKE, Lamp } from "../ui/primitives";
import { CopyButton, Fact, Section } from "../ui/Section";
import { StatusFacts } from "./StatusFacts";

export function SelfPage({ self, onAddDevice, onOpenSettings }: { self: SelfInfo; onAddDevice: () => void; onOpenSettings: () => void }) {
  const paired = useHub((s) => s.paired);
  const settings = useHub((s) => s.settings);
  const online = onlineCount(paired);
  const now = useNow(5000);

  return (
    <article className="page device-page" aria-labelledby="device-title">
      <header className="device-head">
        <DeviceIcon type={self.device_type} className="device-head__icon" />
        <div className="device-head__titles">
          <h1 className="device-head__name" id="device-title">
            {self.name}
          </h1>
          <p className="device-head__kind">{deviceKindLine(self.device_type, self.platform)} · This device</p>
        </div>
        <div className="device-head__actions">
          <Button icon={<Pencil strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={onOpenSettings}>
            Rename
          </Button>
        </div>
      </header>

      <div className="state-line" data-state="online">
        <Lamp state="online" large label={false} />
        <span className="state-line__state">Hub running</span>
        <span className="state-line__detail num">
          {paired.length === 0
            ? "No paired devices yet"
            : `${online} of ${paired.length} paired ${paired.length === 1 ? "device" : "devices"} connected`}
        </span>
      </div>

      {paired.length === 0 ? (
        <section className="empty first-device" aria-labelledby="first-device-title">
          <h2 className="empty__title" id="first-device-title">
            Pair your first device
          </h2>
          <p className="empty__text">
            Install AxiHub on your phone, tablet or another computer and open it. Then pair it from here, by confirmation code on the same network or with a
            pairing code from anywhere. Each paired device gets its own tab.
          </p>
          <div>
            <Button variant="primary" icon={<Plus strokeWidth={ICON_STROKE} aria-hidden="true" />} onClick={onAddDevice}>
              Add a device
            </Button>
          </div>
        </section>
      ) : null}

      <Section title="This device">
        <dl className="facts">
          <Fact label="Name" detail="What your other devices see.">
            {self.name}
          </Fact>
          <Fact label="AxiHub">
            <span className="num">Version {self.app_version}</span>
          </Fact>
          <Fact label="Network" detail={settings?.local_network_only ? "Relays and internet lookups are off. Devices away from this network cannot connect." : undefined}>
            {settings?.local_network_only ? "Local network only" : "Local network and relays"}
          </Fact>
          <Fact label="Device ID" detail="Its public key. Other devices know it by this, not by its name.">
            <span className="id-row">
              <span className="mono selectable id-text" title={self.id}>
                {formatDeviceId(self.id, "full")}
              </span>
              <CopyButton text={self.id} label="Device ID" />
            </span>
          </Fact>
        </dl>
      </Section>

      <Section title="Status">
        {self.status ? (
          <StatusFacts status={self.status} now={now} />
        ) : (
          <p className="note">This device has not read its own status yet. It appears here within a few seconds of starting.</p>
        )}
      </Section>

      <Section title="Shares">
        {self.capabilities.length === 0 ? (
          <p className="note">This device does not share anything with paired devices.</p>
        ) : (
          <ul className="cap-list">
            {self.capabilities.map((cap) => {
              const info = describeCapability(cap.id);
              return (
                <li key={cap.id} className="cap">
                  <div className="cap__text">
                    <span className="cap__title">{info.title}</span>
                    <span className="cap__desc">{describeOwnCapability(cap.id)}</span>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </Section>
    </article>
  );
}
