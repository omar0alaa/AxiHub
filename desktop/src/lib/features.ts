/**
 * Whether a phase 2 feature can be used with a device. It comes from the backend, never from
 * which backend is selected:
 *
 * 1. This device's hub must implement it: its own `get_self().capabilities` lists it. A core
 *    without phase 2 lists only "status", so every phase 2 area shows as not available yet.
 * 2. The other device must offer it (its capabilities from its last hello, kept while offline).
 * 3. It must not be switched off for that device (`disabled_capabilities`).
 *
 * Whether the device is online is separate: history is readable offline, sending is not.
 */
import type { Capability, CapabilityRole, PairedDevice, Phase2Capability, Phase3Capability, SelfInfo } from "../api/contract";

/** Every capability a device page can use. */
export type FeatureId = Phase2Capability | Phase3Capability;

export type Availability =
  /** usable (subject to being online) */
  | { state: "ready" }
  /** this device's hub does not implement it */
  | { state: "no_core" }
  /** the other device does not offer it; `known` is false while it has not said what it offers */
  | { state: "no_peer"; known: boolean }
  /** switched off for this device by the user */
  | { state: "off" };

/**
 * The roles each side needs. The contract leaves roles per capability open; the one firm case is
 * notifications, where the desktop is a sink only (being a source is deferred) and the other device
 * must be a source. For the rest, offering the capability at all is enough.
 */
const NEEDS: Record<FeatureId, { self: CapabilityRole[]; peer: CapabilityRole[] }> = {
  clipboard: { self: [], peer: [] },
  notifications: { self: ["sink"], peer: ["source"] },
  files: { self: [], peer: [] },
  link: { self: [], peer: [] },
  ring: { self: [], peer: [] },
  // Phase 3: this computer shows and controls; the other device has the phone line, plays, serves
  // folders or captures its screen.
  sms: { self: ["sink"], peer: ["source"] },
  calls: { self: ["sink"], peer: ["source"] },
  media: { self: ["sink"], peer: ["source"] },
  storage: { self: ["sink"], peer: ["source"] },
  screen: { self: ["sink"], peer: ["source"] },
};

function offers(caps: readonly Capability[], id: string, roles: readonly CapabilityRole[]): boolean {
  const cap = caps.find((c) => c.id === id);
  return !!cap && roles.every((r) => cap.roles.includes(r));
}

/** Whether this device's hub implements the capability (in the role this device needs). */
export function selfSupports(self: SelfInfo | null, id: FeatureId): boolean {
  return !!self && offers(self.capabilities, id, NEEDS[id].self);
}

export function availability(self: SelfInfo | null, device: PairedDevice, id: FeatureId): Availability {
  if (!selfSupports(self, id)) return { state: "no_core" };
  if (device.capabilities.length === 0) return { state: "no_peer", known: false };
  if (!offers(device.capabilities, id, NEEDS[id].peer)) return { state: "no_peer", known: true };
  if (device.disabled_capabilities.includes(id)) return { state: "off" };
  return { state: "ready" };
}

export function isReady(a: Availability): boolean {
  return a.state === "ready";
}

/** Whether the device offers a capability with a role (whatever this computer does), from its last hello. */
export function peerOffers(device: PairedDevice, id: FeatureId, role: CapabilityRole = "source"): boolean {
  return offers(device.capabilities, id, [role]);
}

/** The whole set for one device, computed once per render. */
export type DeviceFeatures = Record<Phase2Capability, Availability>;

export function deviceFeatures(self: SelfInfo | null, device: PairedDevice): DeviceFeatures {
  return {
    clipboard: availability(self, device, "clipboard"),
    notifications: availability(self, device, "notifications"),
    files: availability(self, device, "files"),
    link: availability(self, device, "link"),
    ring: availability(self, device, "ring"),
  };
}

/** One line saying why a feature cannot be used with a device, or null when it can. */
export function unavailableReason(a: Availability, deviceName: string, what: string): string | null {
  switch (a.state) {
    case "ready":
      return null;
    case "no_core":
      return `${what} is not available yet on this computer.`;
    case "no_peer":
      return a.known
        ? `${deviceName} does not offer ${what.toLowerCase()}. Updating AxiHub there may add it.`
        : `${deviceName} tells this computer what it can do when it connects. Nothing has arrived yet.`;
    case "off":
      return `You switched ${what.toLowerCase()} off for ${deviceName}.`;
  }
}

/** The views inside a device page. */
export type DeviceTabId = "overview" | "screen" | "notifications" | "files" | "details";

export const DEVICE_TAB_IDS: readonly DeviceTabId[] = ["overview", "screen", "notifications", "files", "details"];

const usable = (a: Availability) => a.state === "ready" || a.state === "off";

/**
 * Which views a device page has. Overview and Details always; Screen for an Android device (its
 * screen is shown with scrcpy over adb, which needs nothing from the AxiHub app, so it does not
 * depend on capabilities); Notifications when the device is a notification source this computer
 * can show; Files when files or links can be used with it (or are only switched off, so the switch
 * can be found again).
 */
export function deviceTabs(features: DeviceFeatures, opts: { android?: boolean } = {}): DeviceTabId[] {
  const tabs: DeviceTabId[] = ["overview"];
  if (opts.android) tabs.push("screen");
  if (usable(features.notifications)) tabs.push("notifications");
  if (usable(features.files) || usable(features.link)) tabs.push("files");
  tabs.push("details");
  return tabs;
}

export interface DropVerdict {
  ok: boolean;
  /** Why not, in one line, when not. */
  message: string;
}

/** Whether files dropped on a device's tab or page can be sent to it now. */
export function dropVerdict(device: PairedDevice, features: DeviceFeatures): DropVerdict {
  const reason = unavailableReason(features.files, device.name, "Sending files");
  if (reason) return { ok: false, message: reason };
  if (device.state !== "online") return { ok: false, message: `${device.name} is offline. Files can be sent once it is back.` };
  return { ok: true, message: "" };
}
