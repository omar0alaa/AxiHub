/**
 * The feature areas a device page can hold, in the order they appear, and the human names of
 * capabilities.
 *
 * An area is listed under "Not available yet" (plain text, no controls) when its UI is not built,
 * or when its capability is built here but this device's hub does not implement it (its own
 * capabilities from get_self do not include it). Phase 2's areas are built; with a core that has
 * no phase 2 they still show in that list, so nothing pretends to work.
 */
import type { DeviceType, Platform } from "../api/contract";

export type FeatureAreaId = "status" | "clipboard" | "notifications" | "files" | "screen" | "media" | "messages";

export interface FeatureArea {
  id: FeatureAreaId;
  title: string;
  /** What it does, in one line, phrased for this kind of device. */
  summary: (target: AreaTarget) => string;
  /** The capability id in the protocol, once it exists. */
  capability: string | null;
  /** Roadmap phase that delivers it (docs/06-roadmap.md). */
  phase: number;
  /** The UI for it exists in this app. */
  built: boolean;
  appliesTo: (target: AreaTarget) => boolean;
}

export interface AreaTarget {
  device_type: DeviceType;
  platform: Platform | null;
}

const isAndroid = (t: AreaTarget) => t.platform === "android" || (t.platform === null && (t.device_type === "phone" || t.device_type === "tablet"));
const isComputer = (t: AreaTarget) => t.device_type === "desktop" || t.device_type === "laptop";

export const FEATURE_AREAS: readonly FeatureArea[] = [
  {
    id: "status",
    title: "Status",
    summary: () => "Battery, charging and network, shared both ways.",
    capability: "status",
    phase: 1,
    built: true,
    appliesTo: () => true,
  },
  {
    id: "notifications",
    title: "Notifications",
    summary: () => "Its notifications on this computer, with reply, dismiss and a history.",
    capability: "notifications",
    phase: 2,
    built: true,
    appliesTo: isAndroid,
  },
  {
    id: "clipboard",
    title: "Clipboard",
    summary: () => "Copy here, paste there, both ways.",
    capability: "clipboard",
    phase: 2,
    built: true,
    appliesTo: () => true,
  },
  {
    id: "files",
    title: "Files and links",
    summary: () => "Send files and links, and ring it to find it.",
    capability: "files",
    phase: 2,
    built: true,
    appliesTo: () => true,
  },
  {
    // An Android device's screen has its own view (the Screen tab, phase 3); a computer's screen
    // comes with "computers as targets" (phase 5).
    id: "screen",
    title: "Screen",
    summary: (t) => (isComputer(t) ? "View and control its screen." : "Mirror and control its screen in a window."),
    capability: null,
    phase: 5,
    built: false,
    appliesTo: (t) => !isAndroid(t),
  },
  {
    id: "media",
    title: "Media",
    summary: () => "See what is playing and control it.",
    capability: null,
    phase: 3,
    built: false,
    appliesTo: () => true,
  },
  {
    id: "messages",
    title: "Calls and messages",
    summary: () => "Read and send texts, answer calls on this computer.",
    capability: null,
    phase: 4,
    built: false,
    appliesTo: (t) => t.device_type === "phone",
  },
];

/**
 * Areas planned for this device that cannot be used yet, in roadmap order: not built, or built but
 * not implemented by this device's hub (`supported` holds the capability IDs it implements).
 */
export function upcomingAreas(target: AreaTarget, supported: ReadonlySet<string> = new Set()): FeatureArea[] {
  // Phase 1 capabilities are in every hub; later ones only when this device's hub lists them.
  const unsupported = (a: FeatureArea) => a.phase > 1 && a.capability !== null && !supported.has(a.capability);
  return FEATURE_AREAS.filter((a) => a.appliesTo(target) && (!a.built || unsupported(a))).sort((a, b) => a.phase - b.phase);
}

const CAPABILITY_INFO: Record<string, { title: string; description: string; self: string }> = {
  status: {
    title: "Status",
    description: "Share battery, charging and network state with this device, and receive its own.",
    self: "Sends its battery, charging and network state to paired devices when it changes. Switch it off per device on that device's tab.",
  },
  clipboard: {
    title: "Clipboard",
    description: "Copy on one device, paste on the other, both ways.",
    self: "Sends what you copy here to paired devices and puts what they copy on this clipboard. Switch it off per device, or change it in Settings.",
  },
  notifications: {
    title: "Notifications",
    description: "Its notifications on this computer, with reply and dismiss, and a history kept here.",
    self: "Shows other devices' notifications here and keeps their history. This computer's own notifications are not shared.",
  },
  files: {
    title: "Files",
    description: "Send files to it, and receive the ones it sends.",
    self: "Receives files from paired devices into the folder set in Settings, and sends files to them.",
  },
  link: {
    title: "Links",
    description: "Send it a link or a short text, and receive the ones it sends.",
    self: "Receives links and short texts from paired devices, and sends them.",
  },
  ring: {
    title: "Ring",
    description: "Ring it to find it, and let it ring this computer.",
    self: "Plays a sound when a paired device asks, until you stop it.",
  },
};

/** Human title and description for a capability id the other device offers. */
export function describeCapability(id: string): { title: string; description: string; known: boolean } {
  const info = CAPABILITY_INFO[id];
  if (info) return { title: info.title, description: info.description, known: true };
  return { title: id, description: "Offered by the other device. This version of AxiHub cannot use it yet.", known: false };
}

/** What this device does with a capability it offers, for its own page. */
export function describeOwnCapability(id: string): string {
  return CAPABILITY_INFO[id]?.self ?? describeCapability(id).description;
}
