/** Pure formatting helpers. English only for now; every string the UI derives from data lives here. */
import type { DeviceStatus, DeviceType, NetworkKind, PathKind, Platform } from "../api/contract";

/** "123456" → "123 456". Anything that is not six digits is returned as is. */
export function formatPairingCode(code: string): string {
  return /^\d{6}$/.test(code) ? `${code.slice(0, 3)} ${code.slice(3)}` : code;
}

/** Remaining time as "1:43". Never negative. */
export function formatCountdown(ms: number): string {
  const total = Math.max(0, Math.ceil(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes}:${String(seconds).padStart(2, "0")}`;
}

export function formatRtt(ms: number): string {
  if (ms < 1) return "under 1 ms";
  return `${Math.round(ms)} ms`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "12 Nov 2026", or "12 Nov" within the same year as `now`. */
export function formatDate(time: number, now: number = Date.now()): string {
  const d = new Date(time);
  const sameYear = d.getFullYear() === new Date(now).getFullYear();
  const base = `${d.getDate()} ${MONTHS[d.getMonth()]}`;
  return sameYear ? base : `${base} ${d.getFullYear()}`;
}

/** "14:05" (24-hour, local). */
export function formatClock(time: number, withSeconds = false): string {
  const d = new Date(time);
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (!withSeconds) return `${hh}:${mm}`;
  return `${hh}:${mm}:${String(d.getSeconds()).padStart(2, "0")}`;
}

const WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

function dayStart(t: number): number {
  const d = new Date(t);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** Whole days between two times by the calendar (0 today, 1 yesterday). */
export function daysAgo(time: number, now: number = Date.now()): number {
  return Math.round((dayStart(now) - dayStart(time)) / 86_400_000);
}

/** A day heading in a list (spec/phase3.md): "Today", "Yesterday", the weekday within a week, else the date. */
export function dayHeading(time: number, now: number = Date.now()): string {
  const n = daysAgo(time, now);
  if (n <= 0) return "Today";
  if (n === 1) return "Yesterday";
  if (n < 7) return WEEKDAYS[new Date(time).getDay()]!;
  return formatDate(time, now);
}

/** A row's time in a list: "21:45" today, "Yesterday", the weekday's first three letters, else the date. */
export function listTime(time: number, now: number = Date.now()): string {
  const n = daysAgo(time, now);
  if (n <= 0) return formatClock(time);
  if (n === 1) return "Yesterday";
  if (n < 7) return WEEKDAYS[new Date(time).getDay()]!.slice(0, 3);
  return formatDate(time, now);
}

/** A length of time as a call or a track shows it: "0:42", "3:07", "1:02:03". */
export function formatDuration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor(s / 60) % 60;
  const sec = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** Short relative time: "just now", "4 min ago", "2 h ago", "yesterday", "3 days ago", then a date. */
export function formatRelative(time: number, now: number = Date.now()): string {
  const diff = now - time;
  if (diff < 45_000) return "just now";
  const minutes = Math.round(diff / 60_000);
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(diff / 3_600_000);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(diff / 86_400_000);
  if (days === 1) return "yesterday";
  if (days < 7) return `${days} days ago`;
  return formatDate(time, now);
}

export function deviceTypeLabel(type: DeviceType): string {
  return { phone: "Phone", tablet: "Tablet", desktop: "Desktop", laptop: "Laptop" }[type];
}

export function platformLabel(platform: Platform | null): string | null {
  if (!platform) return null;
  return { android: "Android", windows: "Windows", linux: "Linux" }[platform];
}

export function pathLabel(path: PathKind): string {
  return path === "direct" ? "Direct" : "Relayed";
}

export function networkLabel(network: NetworkKind | null): string | null {
  if (!network) return null;
  return { wifi: "Wi-Fi", ethernet: "Ethernet", cellular: "Mobile data", none: "No network" }[network];
}

/** "Phone · Android", or just "Phone" before the platform is known. */
export function deviceKindLine(type: DeviceType, platform: Platform | null): string {
  const p = platformLabel(platform);
  return p ? `${deviceTypeLabel(type)} · ${p}` : deviceTypeLabel(type);
}

export type BatteryLevel = "full" | "ok" | "low" | "critical";

export interface BatteryView {
  percent: number;
  level: BatteryLevel;
  /** "Charging", "On battery", "Fully charged", or "Plugged in" */
  label: string;
}

/** null when the device reports no battery. */
export function batteryView(status: DeviceStatus | null): BatteryView | null {
  if (!status || status.battery_percent === null) return null;
  const percent = Math.max(0, Math.min(100, Math.round(status.battery_percent)));
  const level: BatteryLevel = percent >= 95 ? "full" : percent > 20 ? "ok" : percent > 10 ? "low" : "critical";
  let label = "On battery";
  if (status.charging === true) label = percent >= 100 ? "Fully charged" : "Charging";
  else if (status.charging === null) label = "Charging state unknown";
  return { percent, level, label };
}

/** Device IDs are 64 hex characters. Shown as eight groups of eight in full, or "3f9ac21e…77d0" short. */
export function formatDeviceId(id: string, mode: "short" | "full" = "short"): string {
  if (mode === "short") return id.length > 14 ? `${id.slice(0, 8)}…${id.slice(-4)}` : id;
  return id.match(/.{1,8}/g)?.join(" ") ?? id;
}

/** Pairing tokens are long; this breaks them into groups of four so they can be read and compared. */
export function groupToken(token: string, size = 4): string {
  return token.match(new RegExp(`.{1,${size}}`, "g"))?.join(" ") ?? token;
}

/** Pairing codes are shown grouped with spaces for reading; the core gets them without any whitespace. */
export function normaliseToken(raw: string): string {
  return raw.replace(/\s+/g, "");
}

export { sentence } from "./text";
