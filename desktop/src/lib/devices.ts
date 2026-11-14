/** View logic for devices: ordering, state summaries and change tracking. */
import type { ConnectionState, NearbyDevice, PairedDevice, PairingSession } from "../api/contract";
import { isTerminalStage } from "../api/contract";
import { formatRelative, formatRtt, pathLabel } from "./format";

/**
 * Tabs keep the order devices were paired in, so a device never jumps around the
 * rail when it connects or drops. Ties fall back to the name.
 */
export function orderPaired(devices: readonly PairedDevice[]): PairedDevice[] {
  return [...devices].sort((a, b) => a.paired_at - b.paired_at || a.name.localeCompare(b.name));
}

export function stateLabel(state: ConnectionState): string {
  return { online: "Online", connecting: "Connecting", offline: "Offline" }[state];
}

/**
 * One line under a device's name, chosen for a glance:
 * "Direct · 18 ms", "Relayed · 74 ms", "Connecting…", "Last seen 2 h ago", "Never connected".
 */
export function connectionDetail(device: PairedDevice, now: number = Date.now()): string {
  switch (device.state) {
    case "online": {
      const path = device.path ? pathLabel(device.path) : "Online";
      return device.rtt_ms !== null ? `${path} · ${formatRtt(device.rtt_ms)}` : path;
    }
    case "connecting":
      return "Connecting…";
    case "offline":
      return device.last_seen !== null ? `Last seen ${formatRelative(device.last_seen, now)}` : "Never connected";
  }
}

/** The shorter line for a rail slot: "Direct · 18 ms", "Connecting…", "Offline · 2 h ago". */
export function railDetail(device: PairedDevice, now: number = Date.now()): string {
  if (device.state !== "offline") return connectionDetail(device, now);
  return device.last_seen !== null ? `Offline · ${formatRelative(device.last_seen, now)}` : "Offline";
}

/**
 * IDs of devices whose connection state settled into something new (online or
 * offline) between two snapshots. "Connecting" is a passage, not a change worth
 * flagging. New and removed devices are not changes.
 */
export function settledStateChanges(prev: readonly PairedDevice[], next: readonly PairedDevice[]): string[] {
  const before = new Map(prev.map((d) => [d.id, d.state]));
  const changed: string[] = [];
  for (const device of next) {
    const was = before.get(device.id);
    if (was === undefined || device.state === "connecting") continue;
    if (was !== device.state) changed.push(device.id);
  }
  return changed;
}

/** Devices on the network that can be paired: not paired yet, and not already in a running session. */
export function pairableNearby(nearby: readonly NearbyDevice[], sessions: readonly PairingSession[]): NearbyDevice[] {
  const busy = new Set(sessions.filter((s) => !isTerminalStage(s.stage)).map((s) => s.peer.id));
  return nearby.filter((d) => !d.paired).sort((a, b) => Number(busy.has(a.id)) - Number(busy.has(b.id)) || a.name.localeCompare(b.name));
}

/** The incoming request the user must answer now, oldest first. */
export function pendingIncoming(sessions: readonly PairingSession[]): PairingSession | null {
  return sessions.find((s) => s.direction === "incoming" && s.stage === "awaiting_confirmation") ?? null;
}

/** Counts for the rail and tray: how many paired devices are online. */
export function onlineCount(devices: readonly PairedDevice[]): number {
  return devices.filter((d) => d.state === "online").length;
}
