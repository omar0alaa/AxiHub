import { describe, expect, it } from "vitest";
import type { NetworkHealth } from "../api/contract";
import { awayRow, healthDetails, homeRow } from "./network";

const base: NetworkHealth = { relay: "connected", relay_name: "relay.example.net", relay_latency_ms: 47.6, discovery: "running", local_addresses: ["192.168.1.24"], updated_at: 0 };

describe("network health rows", () => {
  it("says what works", () => {
    expect(homeRow(base)).toEqual({ tone: "ok", text: "On", note: null });
    expect(awayRow(base, false).text).toBe("Working · 48 ms");
    expect(awayRow({ ...base, relay_latency_ms: null }, false).text).toBe("Working");
  });

  it("says what does not, with what still works", () => {
    const stopped = homeRow({ ...base, discovery: "stopped" });
    expect(stopped.tone).toBe("bad");
    expect(stopped.note).toMatch(/Firewall/);
    expect(homeRow({ ...base, discovery: "restarting" }).text).toBe("Starting again");
    const away = awayRow({ ...base, relay: "unreachable" }, false);
    expect(away).toMatchObject({ tone: "bad", text: "Can’t connect right now" });
    expect(awayRow({ ...base, relay: "connecting" }, false).tone).toBe("wait");
  });

  it("reads as off on the local network only", () => {
    expect(awayRow(base, true)).toMatchObject({ tone: "off", text: "Off: only on your local network" });
    expect(awayRow({ ...base, relay: "off" }, false).tone).toBe("off");
  });

  it("lists the details for a bug report", () => {
    const d = healthDetails(base, () => "21:41");
    expect(d[0]).toEqual(["This PC on the network", "192.168.1.24"]);
    expect(d[1]![1]).toBe("relay.example.net · 48 ms");
    expect(d[2]).toEqual(["Checked", "21:41"]);
    expect(healthDetails({ ...base, local_addresses: [], relay_name: null, relay: "off" }, () => "")[1]![1]).toBe("Off");
  });
});
