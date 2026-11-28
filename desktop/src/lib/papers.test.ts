import { describe, expect, it } from "vitest";
import type { CallRecord, Capability, PairedDevice, SelfInfo, SmsThread } from "../api/contract";
import { currentPaper, missedSince, papersFor, unreadTexts } from "./papers";

const BOTH: ("source" | "sink")[] = ["source", "sink"];
const cap = (id: string, roles = BOTH): Capability => ({ id, roles, version: 1 });
const ALL = ["status", "sms", "calls", "media", "storage", "screen"];

function self(caps: Capability[] = ALL.map((id) => cap(id))): SelfInfo {
  return { id: "me", name: "PC", device_type: "desktop", platform: "windows", app_version: "0.6.0", status: null, capabilities: caps, model: null };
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
    last_seen: 1,
    status: null,
    capabilities: ALL.map((id) => cap(id)),
    disabled_capabilities: [],
    addresses: [],
    model: null,
    ...over,
  };
}

const call = (kind: CallRecord["kind"], time: number): CallRecord => ({ source: "p", id: `c${time}`, seq: time, number: "+15550100", contact_name: null, kind, time, duration_s: 0, sim: null });

describe("a device's papers", () => {
  it("gives a phone Overview, Messages, Calls and Files", () => {
    expect(papersFor(self(), device())).toEqual(["overview", "messages", "calls", "files"]);
  });

  it("keeps a paper switched off for the device, so its switch can be found", () => {
    expect(papersFor(self(), device({ disabled_capabilities: ["sms"] }))).toEqual(["overview", "messages", "calls", "files"]);
  });

  it("gives a device without a phone line only Files, and nothing to a device with only the Overview", () => {
    const tablet = device({ device_type: "tablet", capabilities: [cap("status"), cap("storage")] });
    expect(papersFor(self(), tablet)).toEqual(["overview", "files"]);
    expect(papersFor(self(), device({ capabilities: [cap("status")] }))).toEqual([]);
  });

  it("shows nothing beside the Overview when this computer's core lacks phase 3", () => {
    expect(papersFor(self([cap("status")]), device())).toEqual([]);
    expect(papersFor(self(), null)).toEqual([]);
  });

  it("falls back to the Overview for a paper the device does not have", () => {
    expect(currentPaper(["overview", "files"], "messages")).toBe("overview");
    expect(currentPaper(["overview", "files"], "files")).toBe("files");
    expect(currentPaper([], undefined)).toBe("overview");
  });
});

describe("paper counts", () => {
  it("adds unread texts across conversations", () => {
    expect(unreadTexts(undefined)).toBe(0);
    expect(unreadTexts([{ unread: 2 }, { unread: 0 }, { unread: 3 }] as SmsThread[])).toBe(5);
  });

  it("counts only missed calls after the Calls paper was last seen", () => {
    const history = [call("missed", 300), call("incoming", 250), call("missed", 200), call("missed", 100)];
    expect(missedSince(history, 150).map((c) => c.time)).toEqual([300, 200]);
    expect(missedSince(history, undefined)).toHaveLength(3);
    expect(missedSince(undefined, 0)).toEqual([]);
  });
});
