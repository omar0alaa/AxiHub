/**
 * What the drawing system needs to know about a device, built from the core's data (the paired device or
 * this computer) and the shell's adb facts (the Android model). Only what AxiHub really knows: a face never
 * shows anything else (DESIGN.md 4.1).
 */
import type { ClipboardContent, ConnectionState, DeviceType, NotificationItem, PairedDevice, PathKind, SelfInfo } from "../api/contract";
import type { DeviceScreen } from "../api/screen";
import { formatClock, formatDate, networkLabel } from "../lib/format";
import { webUrl } from "../lib/transfers";
import { MODELS, modelIdFor } from "./models";

/** The id this computer goes by in routes and on the desk. */
export const SELF_ID = "self";

export interface DeskDevice {
  id: string;
  self: boolean;
  name: string;
  kind: DeviceType;
  /** A drawing in MODELS, or null for the kind's generic one. */
  model: string | null;
  /** "OnePlus Ace 3", or the maker and model the device reports; null when unknown. */
  modelName: string | null;
  /** "Android 16", "HarmonyOS", "Windows", "Linux"; null when unknown. */
  system: string | null;
  state: ConnectionState;
  battery: { level: number; charging: boolean } | null;
  /** The Wi-Fi network's name when the device reports it (`DeviceStatus.wifi_name`), else "Wi-Fi",
   * "Ethernet", "Mobile data": never a guess. */
  network: string | null;
  path: PathKind | null;
  rtt: number | null;
  lastSeen: number | null;
  paired: PairedDevice | null;
}

function battery(status: PairedDevice["status"]): DeskDevice["battery"] {
  if (!status || status.battery_percent === null) return null;
  return { level: Math.max(0, Math.min(100, Math.round(status.battery_percent))), charging: status.charging === true };
}

function systemOf(platform: PairedDevice["platform"], screen: DeviceScreen | null | undefined): string | null {
  const f = screen?.facts;
  if (f?.harmony) return "HarmonyOS";
  if (platform === "android") return f?.android_version ? `Android ${f.android_version}` : "Android";
  if (platform === "windows") return "Windows";
  if (platform === "linux") return "Linux";
  return null;
}

function modelOfDevice(name: string, screen: DeviceScreen | null | undefined, reported: string | null = null): { model: string | null; modelName: string | null } {
  const f = screen?.facts;
  // The model the device's own AxiHub reports (core 0.6.0) names it; the drawing comes from it when known.
  if (reported?.trim()) {
    const id = modelIdFor(reported) ?? (f?.model ? modelIdFor(`${f.manufacturer ?? ""} ${f.model}`.trim()) : null) ?? modelIdFor(name);
    return { model: id, modelName: reported.trim() };
  }
  if (f?.model) {
    const text = `${f.manufacturer ?? ""} ${f.model}`.trim();
    const id = modelIdFor(text);
    const known = id ? MODELS[id] : undefined;
    return { model: id, modelName: known ? known.name : text };
  }
  // Without adb facts, a device named after its model ("MatePad 11.5 S") still gets its drawing.
  const id = modelIdFor(name);
  return { model: id, modelName: id ? (MODELS[id]?.name ?? null) : null };
}

export function deskDeviceOf(d: PairedDevice, screen: DeviceScreen | null | undefined): DeskDevice {
  const { model, modelName } = modelOfDevice(d.name, screen, d.model);
  return {
    id: d.id,
    self: false,
    name: d.name,
    kind: d.device_type,
    model,
    modelName,
    system: systemOf(d.platform, screen),
    state: d.state,
    battery: battery(d.status),
    network: (d.status?.network === "wifi" && d.status.wifi_name?.trim()) || networkLabel(d.status?.network ?? null),
    path: d.path,
    rtt: d.rtt_ms,
    lastSeen: d.last_seen,
    paired: d,
  };
}

export function deskSelfOf(self: SelfInfo): DeskDevice {
  return {
    id: SELF_ID,
    self: true,
    name: self.name,
    kind: self.device_type,
    model: self.device_type === "desktop" ? "desktop-tower" : null,
    modelName: self.model?.trim() || null,
    system: self.platform === "windows" ? "Windows" : self.platform === "linux" ? "Linux" : null,
    state: "online",
    battery: battery(self.status),
    network: networkLabel(self.status?.network ?? null),
    path: null,
    rtt: null,
    lastSeen: null,
    paired: null,
  };
}

/** "since 19:12" today, "since Tue" this week, "since 2 Oct" before. */
export function sinceWords(time: number | null, now = Date.now()): string | null {
  if (time === null) return null;
  const d = new Date(time);
  const n = new Date(now);
  if (d.toDateString() === n.toDateString()) return formatClock(time);
  const days = (now - time) / 86_400_000;
  if (days < 6) return ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d.getDay()]!;
  return formatDate(time, now);
}

/** The last copy, as a face and a slip show it. */
export interface ClipView {
  kind: "text" | "image" | "link";
  text: string;
  short: string;
  time: number;
}

export function clipView(c: ClipboardContent | null): ClipView | null {
  if (!c) return null;
  if (c.kind === "image") {
    const name = c.data_path?.split(/[\\/]/).pop() ?? "An image";
    return { kind: "image", text: name, short: name, time: c.time };
  }
  const text = (c.text ?? "").replace(/\s+/g, " ").trim();
  if (!text) return null;
  const link = !!webUrl(text);
  const shown = link ? text.replace(/^https?:\/\//i, "") : text;
  return { kind: link ? "link" : "text", text, short: shown.length > 34 ? `${shown.slice(0, 32)}…` : shown, time: c.time };
}

/** An unread conversation on a phone, as a face, a slip and the desk show it (spec/phase3.md 8.2). */
export interface FaceText {
  thread: string;
  who: string;
  /** Up to two letters; empty for a number without a name (a person glyph is drawn instead). */
  initials: string;
  text: string;
  time: number;
}

/** What plays on a device, as a face says it: one quiet line, never the artwork (8.1). */
export interface FaceMedia {
  title: string;
  artist: string;
  playing: boolean;
}

/** What a face shows beyond the device itself. */
export interface FaceData {
  unread: readonly NotificationItem[];
  /** Unread texts, newest first; they count with the notifications and come first. */
  texts: readonly FaceText[];
  media: FaceMedia | null;
  clip: ClipView | null;
}

export const NO_FACE_DATA: FaceData = { unread: [], texts: [], media: null, clip: null };

/** "MO" for Maya Okafor, "M" for Mum; empty for a number or a short code. */
export function initialsOf(name: string | null | undefined): string {
  const n = (name ?? "").trim();
  if (!n || /^[+\d\s()-]+$/.test(n)) return "";
  return n
    .split(/\s+/)
    .map((w) => w[0] ?? "")
    .slice(0, 2)
    .join("")
    .toUpperCase();
}
