/** View logic for file transfers and received links. */
import { isFinishedTransfer, type Transfer } from "../api/contract";

const UNITS = ["KB", "MB", "GB", "TB"];

/** "0 B", "812 B", "4.2 KB", "12 MB", "1.4 GB". Binary steps, as Windows and KDE show sizes. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  const rounded = value < 10 ? Math.round(value * 10) / 10 : Math.round(value);
  return `${rounded} ${UNITS[unit]}`;
}

/** "photo.jpg", "photo.jpg and 2 more", or "3 files" when there are no names yet. */
export function transferName(t: Transfer): string {
  const first = t.items[0]?.name;
  if (!first) return t.items.length === 1 ? "1 file" : `${t.items.length} files`;
  return t.items.length > 1 ? `${first} and ${t.items.length - 1} more` : first;
}

/** 0 to 1. */
export function transferFraction(t: Transfer): number {
  if (t.state === "done") return 1;
  if (t.bytes_total <= 0) return 0;
  return Math.max(0, Math.min(1, t.bytes_done / t.bytes_total));
}

/** One line under the name: what is happening, or how it ended. */
export function transferStatus(t: Transfer, peerName: string): string {
  const total = formatBytes(t.bytes_total);
  const outgoing = t.direction === "outgoing";
  switch (t.state) {
    case "offered":
      return outgoing ? `Waiting for ${peerName} to accept · ${total}` : `${peerName} wants to send ${total}`;
    case "transferring":
      return `${outgoing ? "Sending" : "Receiving"} · ${formatBytes(t.bytes_done)} of ${total}`;
    case "done":
      return `${outgoing ? `Sent to ${peerName}` : `Received from ${peerName}`} · ${total}`;
    case "failed":
      return t.error ? `Failed: ${t.error}` : "Failed";
    case "cancelled":
      return "Cancelled";
    case "declined":
      return outgoing ? `${peerName} declined it` : "You declined it";
  }
}

/** A device's transfers, newest first. */
export function transfersWith(transfers: readonly Transfer[], deviceId: string): Transfer[] {
  return transfers.filter((t) => t.peer === deviceId).sort((a, b) => b.started_at - a.started_at);
}

export function activeTransfers(transfers: readonly Transfer[]): Transfer[] {
  return transfers.filter((t) => !isFinishedTransfer(t.state));
}

/**
 * Bytes per second from two progress readings, for "3.1 MB/s". Null until there is enough to say
 * (at least half a second apart and some bytes moved).
 */
export function transferRate(prev: { at: number; bytes: number } | undefined, now: { at: number; bytes: number }): number | null {
  if (!prev) return null;
  const dt = (now.at - prev.at) / 1000;
  const db = now.bytes - prev.bytes;
  if (dt < 0.5 || db <= 0) return null;
  return db / dt;
}

/** The web address to open for received text, or null when it is not a single web link. Mirrors src-tauri/src/platform/link.rs. */
export function webUrl(text: string): string | null {
  const t = text.trim();
  if (!t || t.length > 4096 || /[\s\p{Cc}]/u.test(t)) return null;
  const lower = t.toLowerCase();
  let url: string;
  let rest: string;
  if (lower.startsWith("https://") || lower.startsWith("http://")) {
    url = t;
    rest = t.slice(t.indexOf("://") + 3);
  } else if (lower.startsWith("www.")) {
    url = `https://${t}`;
    rest = t;
  } else {
    return null;
  }
  const host = rest.split(/[/?#]/)[0] ?? "";
  if (!host || host.includes("@") || host.startsWith(".") || host.startsWith(":")) return null;
  return url;
}
