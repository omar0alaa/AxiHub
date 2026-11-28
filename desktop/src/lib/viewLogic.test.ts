import { describe, expect, it } from "vitest";
import { HubError, isTerminalStage, toHubError, type PairedDevice, type PairingSession } from "../api/contract";
import { backOf, resolveRoute, routeKey } from "../app/route";
import { connectionDetail, orderPaired, pairableNearby, pendingIncoming, railDetail, settledStateChanges } from "./devices";
import { describeCapability, upcomingAreas } from "./featureAreas";
import {
  batteryView,
  formatCountdown,
  formatDeviceId,
  formatPairingCode,
  formatRelative,
  groupToken,
  normaliseToken,
  sentence,
} from "./format";
import { filterLogs, mergeLogs } from "./logs";

const NOW = Date.UTC(2026, 10, 13, 12, 0, 0);

function device(over: Partial<PairedDevice> = {}): PairedDevice {
  return {
    id: "a".repeat(64),
    name: "Phone",
    device_type: "phone",
    platform: "android",
    paired_at: 1,
    state: "online",
    path: "direct",
    rtt_ms: 18,
    last_seen: NOW,
    status: null,
    capabilities: [],
    disabled_capabilities: [],
    addresses: [],
    model: null,
    ...over,
  };
}

function session(over: Partial<PairingSession> = {}): PairingSession {
  return {
    session_id: "s1",
    peer: { id: "b".repeat(64), name: "Den", device_type: "desktop" },
    direction: "outgoing",
    method: "code",
    stage: "connecting",
    code: null,
    error: null,
    expires_at: NOW + 90_000,
    ...over,
  };
}

describe("format", () => {
  it("splits the pairing code into two groups of three", () => {
    expect(formatPairingCode("482913")).toBe("482 913");
    expect(formatPairingCode("12345")).toBe("12345");
  });

  it("counts down in minutes and seconds, never below zero", () => {
    expect(formatCountdown(120_000)).toBe("2:00");
    expect(formatCountdown(61_001)).toBe("1:02");
    expect(formatCountdown(-5)).toBe("0:00");
  });

  it("says relative times briefly", () => {
    expect(formatRelative(NOW - 10_000, NOW)).toBe("just now");
    expect(formatRelative(NOW - 4 * 60_000, NOW)).toBe("4 min ago");
    expect(formatRelative(NOW - (2 * 60 + 17) * 60_000, NOW)).toBe("2 h ago");
    expect(formatRelative(NOW - 30 * 3_600_000, NOW)).toBe("yesterday");
    expect(formatRelative(NOW - 3 * 86_400_000, NOW)).toBe("3 days ago");
    expect(formatRelative(NOW - 20 * 86_400_000, NOW)).toBe("24 Oct");
  });

  it("describes battery state, including no battery", () => {
    expect(batteryView(null)).toBeNull();
    expect(batteryView({ battery_percent: null, charging: null, network: "ethernet", updated_at: 0, wifi_name: null })).toBeNull();
    expect(batteryView({ battery_percent: 64, charging: false, network: "wifi", updated_at: 0, wifi_name: null })).toEqual({ percent: 64, level: "ok", label: "On battery" });
    expect(batteryView({ battery_percent: 100, charging: true, network: null, updated_at: 0, wifi_name: null })).toMatchObject({ level: "full", label: "Fully charged" });
    expect(batteryView({ battery_percent: 9, charging: true, network: null, updated_at: 0, wifi_name: null })).toMatchObject({ level: "critical", label: "Charging" });
  });

  it("shortens and groups device IDs", () => {
    const id = "0123456789abcdef".repeat(4);
    expect(formatDeviceId(id)).toBe("01234567…cdef");
    expect(formatDeviceId(id, "full").split(" ")).toHaveLength(8);
  });

  it("groups tokens for reading and strips the grouping back out", () => {
    const token = "axihub0:abcdef:ghijkl";
    const shown = groupToken(token);
    expect(shown).toBe("axih ub0: abcd ef:g hijk l");
    expect(normaliseToken(shown)).toBe(token);
  });

  it("groups a real token whatever its device name holds, dots included", () => {
    const token = `axihub0:${"a1".repeat(32)}:ABCDEFGH:1795000000:PC.home`;
    expect(normaliseToken(groupToken(token))).toBe(token);
  });

  it("makes the core's lower-case reasons into sentences", () => {
    expect(sentence("declined on the other device")).toBe("Declined on the other device.");
    expect(sentence("Already a sentence.")).toBe("Already a sentence.");
    expect(sentence("  ")).toBe("");
  });
});

describe("devices", () => {
  it("keeps tabs in pairing order whatever their state", () => {
    const list = [device({ id: "2", paired_at: 20, state: "online" }), device({ id: "1", paired_at: 10, state: "offline" })];
    expect(orderPaired(list).map((d) => d.id)).toEqual(["1", "2"]);
  });

  it("summarises the connection in one line", () => {
    expect(connectionDetail(device(), NOW)).toBe("Direct · 18 ms");
    expect(connectionDetail(device({ path: "relay", rtt_ms: 74 }), NOW)).toBe("Relayed · 74 ms");
    expect(connectionDetail(device({ state: "connecting", path: null }), NOW)).toBe("Connecting…");
    expect(connectionDetail(device({ state: "offline", last_seen: NOW - 7_200_000 }), NOW)).toBe("Last seen 2 h ago");
    expect(connectionDetail(device({ state: "offline", last_seen: null }), NOW)).toBe("Never connected");
    expect(railDetail(device({ state: "offline", last_seen: NOW - 7_200_000 }), NOW)).toBe("Offline · 2 h ago");
  });

  it("flags devices that went online or offline, not ones passing through connecting", () => {
    const before = [device({ id: "a", state: "online" }), device({ id: "b", state: "offline" }), device({ id: "c", state: "online" })];
    const after = [device({ id: "a", state: "offline" }), device({ id: "b", state: "connecting" }), device({ id: "c", state: "online" }), device({ id: "new" })];
    expect(settledStateChanges(before, after)).toEqual(["a"]);
    expect(settledStateChanges([device({ id: "b", state: "connecting" })], [device({ id: "b", state: "online" })])).toEqual(["b"]);
  });

  it("lists only unpaired nearby devices, busy ones last", () => {
    const nearby = [
      { id: "x", name: "Zed", device_type: "laptop" as const, platform: null, paired: false },
      { id: "y", name: "Alpha", device_type: "phone" as const, platform: null, paired: false },
      { id: "z", name: "Mine", device_type: "phone" as const, platform: "android" as const, paired: true },
    ];
    const busy = [session({ peer: { id: "y", name: "Alpha", device_type: "phone" } })];
    expect(pairableNearby(nearby, busy).map((d) => d.id)).toEqual(["x", "y"]);
    expect(pairableNearby(nearby, []).map((d) => d.id)).toEqual(["y", "x"]);
  });

  it("treats cancelled as an ended pairing, and never as one that needs an answer", () => {
    expect(isTerminalStage("cancelled")).toBe(true);
    expect(pendingIncoming([session({ direction: "incoming", stage: "cancelled" })])).toBeNull();
    expect(pairableNearby([{ id: "y", name: "A", device_type: "phone", platform: null, paired: false }], [session({ stage: "cancelled", peer: { id: "y", name: "A", device_type: "phone" } })])).toHaveLength(1);
  });

  it("finds an incoming token request: it awaits confirmation with no code", () => {
    const token = session({ session_id: "tok", direction: "incoming", method: "token", stage: "awaiting_confirmation", code: null });
    expect(pendingIncoming([token])?.session_id).toBe("tok");
  });

  it("finds the incoming request that needs an answer", () => {
    expect(pendingIncoming([session()])).toBeNull();
    const incoming = session({ session_id: "in", direction: "incoming", stage: "awaiting_confirmation", code: "123456" });
    expect(pendingIncoming([session(), incoming])?.session_id).toBe("in");
    expect(pendingIncoming([{ ...incoming, stage: "waiting_for_peer" }])).toBeNull();
  });
});

describe("feature areas", () => {
  it("plans calls and messages for phones only, notifications for Android only", () => {
    const phone = upcomingAreas({ device_type: "phone", platform: "android" }).map((a) => a.id);
    const laptop = upcomingAreas({ device_type: "laptop", platform: "linux" }).map((a) => a.id);
    expect(phone).toContain("messages");
    expect(phone).toContain("notifications");
    expect(laptop).not.toContain("messages");
    expect(laptop).not.toContain("notifications");
    expect(phone).not.toContain("status"); // built, so not "upcoming"
  });

  it("lists upcoming areas in roadmap order", () => {
    const phases = upcomingAreas({ device_type: "phone", platform: "android" }).map((a) => a.phase);
    expect(phases).toEqual([...phases].sort((a, b) => a - b));
  });

  it("names known capabilities and admits unknown ones", () => {
    expect(describeCapability("status")).toMatchObject({ title: "Status", known: true });
    expect(describeCapability("teleport")).toMatchObject({ title: "teleport", known: false });
  });
});

describe("routes", () => {
  it("goes back to the desk when the open device is unpaired", () => {
    expect(resolveRoute({ view: "device", id: "gone" }, ["d1"])).toEqual({ view: "home" });
    expect(resolveRoute({ view: "history", id: "gone" }, ["d1"])).toEqual({ view: "home" });
    expect(resolveRoute({ view: "device", id: "d1" }, ["d1"])).toEqual({ view: "device", id: "d1" });
    expect(resolveRoute({ view: "device", id: "self" }, [])).toEqual({ view: "device", id: "self" });
    expect(resolveRoute({ view: "device", id: "adb:SERIAL01" }, [])).toEqual({ view: "device", id: "adb:SERIAL01" });
    expect(resolveRoute({ view: "settings" }, [])).toEqual({ view: "settings" });
  });

  it("knows where Back goes", () => {
    expect(backOf({ view: "device", id: "d1" })).toEqual({ view: "home" });
    expect(backOf({ view: "history", id: "d1" })).toEqual({ view: "device", id: "d1" });
    expect(backOf({ view: "appmodes", id: "d1", from: "settings" })).toEqual({ view: "settings", sec: "notif" });
    expect(backOf({ view: "appmodes", id: "d1", from: "device" })).toEqual({ view: "device", id: "d1" });
    expect(backOf({ view: "transfers" })).toEqual({ view: "home" });
  });

  it("keys a route by its view and device", () => {
    expect(routeKey({ view: "device", id: "d1", reply: "k" })).toBe(routeKey({ view: "device", id: "d1" }));
    expect(routeKey({ view: "device", id: "d1" })).not.toBe(routeKey({ view: "history", id: "d1" }));
  });
});

describe("logs", () => {
  const lines = [
    { time: 1, level: "debug" as const, message: "d" },
    { time: 2, level: "info" as const, message: "i" },
    { time: 3, level: "warn" as const, message: "w" },
    { time: 4, level: "error" as const, message: "e" },
  ];
  it("filters by minimum level", () => {
    expect(filterLogs(lines, "all")).toHaveLength(4);
    expect(filterLogs(lines, "info").map((l) => l.message)).toEqual(["i", "w", "e"]);
    expect(filterLogs(lines, "warn").map((l) => l.message)).toEqual(["w", "e"]);
    expect(filterLogs(lines, "error").map((l) => l.message)).toEqual(["e"]);
  });
});

describe("log history", () => {
  const entry = (time: number, message: string, level: "info" | "warn" = "info") => ({ time, level, message });

  it("shows the core's buffer once when events overlap it, then the newer live lines", () => {
    const history = [entry(1, "a"), entry(2, "b"), entry(3, "c")];
    const live = [entry(3, "c"), entry(4, "d")];
    expect(mergeLogs(history, live, 100).map((l) => l.message)).toEqual(["a", "b", "c", "d"]);
  });

  it("keeps two identical lines when the buffer holds both", () => {
    const history = [entry(1, "same"), entry(1, "same")];
    expect(mergeLogs(history, [entry(1, "same")], 100)).toHaveLength(2);
  });

  it("keeps only the newest lines past the limit", () => {
    const history = Array.from({ length: 10 }, (_, i) => entry(i, `m${i}`));
    expect(mergeLogs(history, [], 3).map((l) => l.message)).toEqual(["m7", "m8", "m9"]);
  });
});

describe("errors from the shell", () => {
  it("keeps the core's kind and message", () => {
    const err = toHubError({ kind: "not_found", message: "that device is not paired" }, "fallback");
    expect(err).toBeInstanceOf(HubError);
    expect(err).toMatchObject({ kind: "not_found", message: "That device is not paired." }); // shown as a sentence
  });

  it("accepts a plain string from Tauri itself, and falls back otherwise", () => {
    expect(toHubError("command nope not found", "x")).toMatchObject({ kind: "failed", message: "Command nope not found." });
    expect(toHubError(undefined, "The hub could not run it.").message).toBe("The hub could not run it.");
    expect(toHubError({ kind: "weird", message: "m" }, "x").kind).toBe("failed");
  });
});
