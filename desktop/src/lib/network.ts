/**
 * Network health (contract 10 "Network health", spec/phase3.md 7.2) as Settings › Network says it: finding
 * devices on this network (local discovery) and reaching them away from home (the relay, a word kept to the
 * details). Plain functions, tested without a UI.
 */
import type { NetworkHealth } from "../api/contract";

export type RowTone = "ok" | "wait" | "bad" | "off";

export interface HealthRow {
  tone: RowTone;
  /** "On", "Working · 48 ms", "Can’t connect right now", ... */
  text: string;
  /** The line under a problem row, or null. */
  note: string | null;
}

export function homeRow(h: NetworkHealth): HealthRow {
  switch (h.discovery) {
    case "running":
      return { tone: "ok", text: "On", note: null };
    case "restarting":
      return { tone: "wait", text: "Starting again", note: null };
    case "stopped":
      return { tone: "bad", text: "Stopped", note: "Devices already connected keep working. Windows Firewall may be blocking new ones from finding this PC." };
  }
}

export function awayRow(h: NetworkHealth, localOnly: boolean): HealthRow {
  if (localOnly || h.relay === "off") return { tone: "off", text: "Off: only on your local network", note: null };
  switch (h.relay) {
    case "connected":
      return { tone: "ok", text: h.relay_latency_ms !== null ? `Working · ${Math.round(h.relay_latency_ms)} ms` : "Working", note: null };
    case "connecting":
      return { tone: "wait", text: "Connecting", note: null };
    case "unreachable":
      return { tone: "bad", text: "Can’t connect right now", note: "Devices on your home network still work. Away from home, they can’t reach this PC until this works again." };
  }
}

/** The details for a bug report: where this PC is, the away connection, when it was checked. */
export function healthDetails(h: NetworkHealth, clock: (t: number) => string): [string, string][] {
  const relay = h.relay_name ? `${h.relay_name}${h.relay_latency_ms !== null ? ` · ${Math.round(h.relay_latency_ms)} ms` : ""}` : h.relay === "off" ? "Off" : "Not reached yet";
  return [
    ["This PC on the network", h.local_addresses.length ? h.local_addresses.join(", ") : "No local address found"],
    ["Away connection (relay)", relay],
    ["Checked", clock(h.updated_at)],
  ];
}
