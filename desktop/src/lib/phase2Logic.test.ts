import { describe, expect, it } from "vitest";
import type { Capability, NotificationItem, PairedDevice, SelfInfo, Transfer } from "../api/contract";
import { upcomingAreas } from "./featureAreas";
import { availability, deviceFeatures, deviceTabs, dropVerdict, unavailableReason } from "./features";
import { appMonogram, applyChange, dayLabel, groupByDay, matchesFilter, mergeItems, oldestSeq, plainActions, replyAction, withoutPaperApps } from "./notifications";
import { formatBytes, transferFraction, transferName, transferRate, transferStatus, webUrl } from "./transfers";

const NOW = new Date(2026, 10, 13, 15, 0, 0).getTime();
const HOUR = 3_600_000;
const BOTH: ("source" | "sink")[] = ["source", "sink"];

const cap = (id: string, roles = BOTH): Capability => ({ id, roles, version: 1 });
const phase2 = (notifRoles = BOTH) => [cap("status"), cap("clipboard"), cap("notifications", notifRoles), cap("files"), cap("link"), cap("ring")];

function self(caps: Capability[] = phase2(["sink"])): SelfInfo {
  return { id: "me", name: "PC", device_type: "desktop", platform: "windows", app_version: "0.1.0", status: null, capabilities: caps, model: null };
}

function device(over: Partial<PairedDevice> = {}): PairedDevice {
  return {
    id: "p",
    name: "Phone",
    device_type: "phone",
    platform: "android",
    paired_at: 1,
    state: "online",
    path: "direct",
    rtt_ms: 10,
    last_seen: NOW,
    status: null,
    capabilities: phase2(),
    disabled_capabilities: [],
    addresses: [],
    model: null,
    ...over,
  };
}

function item(over: Partial<NotificationItem> = {}): NotificationItem {
  return {
    source: "p",
    key: "k1",
    seq: 1,
    app_id: "com.whatsapp",
    app_name: "WhatsApp",
    title: "Sam",
    text: "Hello there",
    time: NOW,
    icon: null,
    actions: [],
    state: "active",
    dismissed_at: null,
    ...over,
  };
}

function transfer(over: Partial<Transfer> = {}): Transfer {
  return {
    id: "t",
    peer: "p",
    direction: "outgoing",
    items: [{ name: "a.pdf", size: 1000, mime: null }],
    bytes_total: 4 * 1024 * 1024,
    bytes_done: 1024 * 1024,
    state: "transferring",
    error: null,
    saved_paths: [],
    started_at: NOW,
    origin: "send",
    ...over,
  };
}

describe("feature availability comes from the backend", () => {
  it("is not available when this computer's hub lacks phase 2, whatever the device offers", () => {
    const a = availability(self([cap("status")]), device(), "clipboard");
    expect(a).toEqual({ state: "no_core" });
    expect(deviceTabs(deviceFeatures(self([cap("status")]), device()))).toEqual(["overview", "details"]);
  });

  it("needs the device to offer it, and says when it has not said yet", () => {
    expect(availability(self(), device({ capabilities: [cap("status")] }), "files")).toEqual({ state: "no_peer", known: true });
    expect(availability(self(), device({ capabilities: [] }), "files")).toEqual({ state: "no_peer", known: false });
  });

  it("needs the device to be a notification source and this computer a sink", () => {
    expect(availability(self(), device(), "notifications").state).toBe("ready");
    expect(availability(self(), device({ capabilities: phase2(["sink"]) }), "notifications")).toEqual({ state: "no_peer", known: true });
    expect(availability(self(phase2(["source"])), device(), "notifications").state).toBe("no_core");
  });

  it("respects a switch turned off for the device, and keeps its tab reachable", () => {
    const off = device({ disabled_capabilities: ["notifications"] });
    expect(availability(self(), off, "notifications")).toEqual({ state: "off" });
    expect(deviceTabs(deviceFeatures(self(), off))).toContain("notifications");
    expect(unavailableReason({ state: "off" }, "Phone", "Notification sync")).toBe("You switched notification sync off for Phone.");
  });

  it("gives a laptop no Notifications tab: computers are not sources", () => {
    const laptop = device({ device_type: "laptop", capabilities: phase2(["sink"]) });
    expect(deviceTabs(deviceFeatures(self(), laptop))).toEqual(["overview", "files", "details"]);
  });

  it("decides what a drop does", () => {
    const features = deviceFeatures(self(), device());
    expect(dropVerdict(device(), features).ok).toBe(true);
    expect(dropVerdict(device({ state: "offline" }), features)).toMatchObject({ ok: false, message: expect.stringContaining("offline") });
    const off = device({ disabled_capabilities: ["files"] });
    expect(dropVerdict(off, deviceFeatures(self(), off)).ok).toBe(false);
  });

  it("lists phase 2 areas as not available yet only while the hub lacks them", () => {
    const target = { device_type: "phone" as const, platform: "android" as const };
    expect(upcomingAreas(target).map((a) => a.id)).toEqual(expect.arrayContaining(["notifications", "clipboard", "files"]));
    const supported = new Set(["status", "clipboard", "notifications", "files", "link", "ring"]);
    // An Android device's screen is built (its own Screen view), so it is not listed.
    expect(upcomingAreas(target, supported).map((a) => a.id)).toEqual(["media", "messages"]);
    const laptop = { device_type: "laptop" as const, platform: "linux" as const };
    expect(upcomingAreas(laptop, supported).map((a) => a.id)).toEqual(["media", "screen"]);
  });
});

describe("notification view logic", () => {
  it("labels days for a person", () => {
    expect(dayLabel(NOW - HOUR, NOW)).toBe("Today");
    expect(dayLabel(NOW - 20 * HOUR, NOW)).toBe("Yesterday");
    expect(["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]).toContain(dayLabel(NOW - 3 * 24 * HOUR, NOW));
    expect(dayLabel(NOW - 20 * 24 * HOUR, NOW)).toBe("24 Oct");
  });

  it("groups by day, keeping one group per day, newest first inside it", () => {
    const items = [
      item({ key: "a", seq: 5, time: NOW - HOUR }),
      item({ key: "b", seq: 4, time: NOW - 26 * HOUR }),
      item({ key: "c", seq: 3, time: NOW - 30 * 60_000 }),
    ];
    const groups = groupByDay(items, NOW);
    expect(groups.map((g) => g.label)).toEqual(["Today", "Yesterday"]);
    expect(groups[0]!.items.map((i) => i.key)).toEqual(["c", "a"]);
  });

  it("merges pages by key, newer seq winning, newest first", () => {
    const merged = mergeItems([item({ key: "a", seq: 9 }), item({ key: "b", seq: 7 })], [item({ key: "b", seq: 3, text: "old" }), item({ key: "c", seq: 2 })]);
    expect(merged.map((i) => [i.key, i.seq])).toEqual([
      ["a", 9],
      ["b", 7],
      ["c", 2],
    ]);
    expect(oldestSeq(merged)).toBe(2);
    expect(oldestSeq([])).toBeNull();
  });

  it("applies live changes to the active list and to a filtered history", () => {
    const list = [item({ key: "a", seq: 2 }), item({ key: "b", seq: 1 })];
    expect(applyChange(list, item({ key: "a", seq: 3, state: "dismissed" }), { keepDismissed: false }).map((i) => i.key)).toEqual(["b"]);
    expect(applyChange(list, item({ key: "a", seq: 3, state: "dismissed" }), { keepDismissed: true })[0]).toMatchObject({ key: "a", state: "dismissed" });
    const filter = { query: "invoice", appId: null };
    expect(applyChange(list, item({ key: "n", seq: 4, text: "Hi" }), { filter, keepDismissed: true }).map((i) => i.key)).toEqual(["a", "b"]);
    expect(applyChange(list, item({ key: "n", seq: 4, text: "Your invoice" }), { filter, keepDismissed: true })[0]?.key).toBe("n");
  });

  it("filters by text and app", () => {
    expect(matchesFilter(item(), { query: "HELLO", appId: null })).toBe(true);
    expect(matchesFilter(item(), { query: "whats", appId: null })).toBe(true);
    expect(matchesFilter(item(), { query: "", appId: "com.other" })).toBe(false);
  });

  it("finds the reply action and the plain ones", () => {
    const n = item({
      actions: [
        { id: "read", label: "Mark as read", input: false },
        { id: "reply", label: "Reply", input: true },
        { id: "a", label: "A", input: false },
        { id: "b", label: "B", input: false },
        { id: "c", label: "C", input: false },
      ],
    });
    expect(replyAction(n)?.id).toBe("reply");
    expect(plainActions(n).map((a) => a.id)).toEqual(["read", "a", "b"]);
    expect(appMonogram("WhatsApp")).toBe("Wh");
    expect(appMonogram("Google Calendar")).toBe("GC");
    expect(appMonogram("  ")).toBe("?");
  });
});

describe("transfer view logic", () => {
  it("formats sizes the way file managers do", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(812)).toBe("812 B");
    expect(formatBytes(4300)).toBe("4.2 KB");
    expect(formatBytes(12 * 1024 * 1024)).toBe("12 MB");
    expect(formatBytes(1.4 * 1024 ** 3)).toBe("1.4 GB");
    expect(formatBytes(-1)).toBe("0 B");
  });

  it("names a transfer and says where it stands", () => {
    expect(transferName(transfer())).toBe("a.pdf");
    expect(transferName(transfer({ items: [{ name: "x", size: 1, mime: null }, { name: "y", size: 1, mime: null }, { name: "z", size: 1, mime: null }] }))).toBe("x and 2 more");
    expect(transferStatus(transfer(), "Phone")).toBe("Sending · 1 MB of 4 MB");
    expect(transferStatus(transfer({ state: "offered" }), "Phone")).toBe("Waiting for Phone to accept · 4 MB");
    expect(transferStatus(transfer({ state: "done", direction: "incoming" }), "Phone")).toBe("Received from Phone · 4 MB");
    expect(transferStatus(transfer({ state: "failed", error: "connection lost" }), "Phone")).toBe("Failed: connection lost");
    expect(transferStatus(transfer({ state: "declined" }), "Phone")).toBe("Phone declined it");
    expect(transferFraction(transfer())).toBe(0.25);
    expect(transferFraction(transfer({ state: "done", bytes_done: 0 }))).toBe(1);
  });

  it("measures speed only from readings far enough apart", () => {
    expect(transferRate(undefined, { at: 1000, bytes: 10 })).toBeNull();
    expect(transferRate({ at: 0, bytes: 0 }, { at: 200, bytes: 100 })).toBeNull();
    expect(transferRate({ at: 0, bytes: 0 }, { at: 1000, bytes: 2048 })).toBe(2048);
  });

  it("opens web links only (mirrors the shell's rule)", () => {
    expect(webUrl(" https://example.com/a ")).toBe("https://example.com/a");
    expect(webUrl("www.example.com")).toBe("https://www.example.com");
    for (const bad of ["example.com", "file:///C:/x", "ms-settings:privacy", "javascript:alert(1)", "https://", "https://u@evil.example", "two words"]) {
      expect(webUrl(bad)).toBeNull();
    }
  });
});

describe("notifications Messages and Calls already show", () => {
  const texts = item({ key: "t", app_id: "com.example.messages", app_name: "Messages" });
  const dialler = item({ key: "d", app_id: "com.example.dialer", app_name: "Phone" });
  const chat = item({ key: "w" });
  const list = [texts, dialler, chat];
  const apps = { messaging_app_id: "com.example.messages", dialer_app_id: "com.example.dialer" };
  const keys = (l: readonly NotificationItem[]) => l.map((n) => n.key);

  it("leaves out the messaging app and the dialler while the papers cover the phone", () => {
    expect(keys(withoutPaperApps(list, apps, { messages: true, calls: true }))).toEqual(["w"]);
  });

  it("keeps the messaging app's notifications while Messages is off, and the dialler's while Calls is", () => {
    expect(keys(withoutPaperApps(list, apps, { messages: false, calls: true }))).toEqual(["t", "w"]);
    expect(keys(withoutPaperApps(list, apps, { messages: true, calls: false }))).toEqual(["d", "w"]);
  });

  it("hides nothing for an app the phone has not named", () => {
    expect(keys(withoutPaperApps(list, { messaging_app_id: null, dialer_app_id: null }, { messages: true, calls: true }))).toEqual(["t", "d", "w"]);
    expect(keys(withoutPaperApps(list, undefined, { messages: true, calls: true }))).toEqual(["t", "d", "w"]);
  });
});
