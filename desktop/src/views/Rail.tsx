import { Plus, ScrollText, Settings as SettingsIcon } from "lucide-react";
import { useEffect, useRef, type KeyboardEvent } from "react";
import type { ConnectionState, DeviceType } from "../api/contract";
import { SELF_TAB, type Route } from "../app/route";
import { orderPaired, railDetail, stateLabel } from "../lib/devices";
import { NARROW_QUERY, useMediaQuery } from "../lib/useMediaQuery";
import { useNow } from "../lib/useNow";
import { useHub } from "../state/hub";
import { DeviceIcon, ICON_STROKE, Lamp, Mark } from "../ui/primitives";

interface Slot {
  id: string;
  name: string;
  type: DeviceType;
  detail: string;
  state: ConnectionState;
  unseen: boolean;
}

export function Rail({
  route,
  onNavigate,
  isMock,
  dropTarget,
}: {
  route: Route;
  onNavigate: (r: Route) => void;
  isMock: boolean;
  /** Files are being dragged over the window: the tab under the pointer, and whether it can take them. */
  dropTarget: { id: string | null; ok: boolean } | null;
}) {
  const self = useHub((s) => s.self);
  const paired = useHub((s) => s.paired);
  const unseen = useHub((s) => s.unseen);
  const now = useNow(15_000);
  const listRef = useRef<HTMLDivElement>(null);
  const horizontal = useMediaQuery(NARROW_QUERY);

  const slots: Slot[] = [];
  if (self) {
    slots.push({ id: SELF_TAB, name: self.name, type: self.device_type, detail: "This device", state: "online", unseen: false });
  }
  for (const d of orderPaired(paired)) {
    slots.push({ id: d.id, name: d.name, type: d.device_type, detail: railDetail(d, now), state: d.state, unseen: !!unseen[d.id] });
  }

  const selectedId = route.view === "device" ? route.id : null;

  // In the narrow top bar the tabs scroll sideways; keep the open one in view.
  useEffect(() => {
    if (!selectedId) return;
    document.getElementById(`tab-${selectedId}`)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [selectedId, horizontal]);
  const focusableId = selectedId && slots.some((s) => s.id === selectedId) ? selectedId : slots[0]?.id;

  const onKeyDown = (e: KeyboardEvent<HTMLButtonElement>, index: number) => {
    const nextKey = horizontal ? "ArrowRight" : "ArrowDown";
    const prevKey = horizontal ? "ArrowLeft" : "ArrowUp";
    let target: number | null = null;
    if (e.key === nextKey) target = (index + 1) % slots.length;
    else if (e.key === prevKey) target = (index - 1 + slots.length) % slots.length;
    else if (e.key === "Home") target = 0;
    else if (e.key === "End") target = slots.length - 1;
    if (target === null) return;
    e.preventDefault();
    const slot = slots[target];
    if (!slot) return;
    onNavigate({ view: "device", id: slot.id });
    listRef.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[target]?.focus();
  };

  const util = (view: "add" | "logs" | "settings", label: string, Icon: typeof Plus) => {
    const current = route.view === view;
    return (
      <button
        type="button"
        className="slot slot--util"
        aria-current={current ? "page" : undefined}
        data-selected={current || undefined}
        onClick={() => onNavigate({ view })}
        title={label}
      >
        <Icon className="slot__icon" strokeWidth={ICON_STROKE} aria-hidden="true" />
        <span className="slot__text">
          <span className="slot__name">{label}</span>
        </span>
      </button>
    );
  };

  return (
    <nav className="rail" aria-label="AxiHub">
      <div className="rail__brand">
        <Mark size={26} />
        <span className="rail__wordmark">AxiHub</span>
        {isMock ? <span className="rail__mock" aria-hidden="true">Mock</span> : null}
      </div>

      <div className="rail__devices" role="tablist" aria-orientation={horizontal ? "horizontal" : "vertical"} aria-label="Devices" ref={listRef}>
        {slots.map((slot, i) => {
          const selected = slot.id === selectedId;
          const stateText = slot.id === SELF_TAB ? "this device" : stateLabel(slot.state).toLowerCase();
          return (
            <button
              key={slot.id}
              type="button"
              role="tab"
              id={`tab-${slot.id}`}
              aria-selected={selected}
              aria-controls="page"
              aria-label={`${slot.name}, ${stateText}${slot.unseen ? ", something new since you last looked" : ""}`}
              tabIndex={slot.id === focusableId ? 0 : -1}
              className={`slot${slot.id === SELF_TAB ? " slot--self" : ""}`}
              data-selected={selected || undefined}
              data-drop-device={slot.id}
              data-drop-target={dropTarget && dropTarget.id === slot.id ? (dropTarget.ok ? "ok" : "blocked") : undefined}
              title={`${slot.name} · ${slot.detail}`}
              onClick={() => onNavigate({ view: "device", id: slot.id })}
              onKeyDown={(e) => onKeyDown(e, i)}
            >
              <span className="slot__glyph">
                <DeviceIcon type={slot.type} className="slot__icon" />
                {slot.unseen ? <span className="slot__unseen" aria-hidden="true" /> : null}
              </span>
              <span className="slot__text">
                <span className="slot__name">{slot.name}</span>
                <span className="slot__detail num">{slot.detail}</span>
              </span>
              <Lamp state={slot.state} onRail={!selected} label={false} />
            </button>
          );
        })}
      </div>

      <div className="rail__util">
        {util("add", "Add device", Plus)}
        {util("logs", "Activity log", ScrollText)}
        {util("settings", "Settings", SettingsIcon)}
      </div>
    </nav>
  );
}
