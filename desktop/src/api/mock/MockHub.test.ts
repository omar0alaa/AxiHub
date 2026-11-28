import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { HubError, PAIRING_OFFER_TTL_MS, PAIRING_SESSION_TIMEOUT_MS, type PairedDevice, type PairingSession } from "../contract";
import { fakeDeviceId, seededRandom } from "./ids";
import { MOCK_TIMING, MockHub } from "./MockHub";

const DEN = fakeDeviceId("den");
const OLD_LAPTOP = fakeDeviceId("old-laptop");

let hub: MockHub;
let stages: PairingSession[];
let pairedEvents: PairedDevice[][];

async function settleDiscovery() {
  await vi.advanceTimersByTimeAsync(MOCK_TIMING.discoveryMs[1] + 10);
}

function stagesOf(sessionId: string) {
  return stages.filter((s) => s.session_id === sessionId).map((s) => s.stage);
}

beforeEach(async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-11-13T12:00:00Z"));
  hub = new MockHub({ random: seededRandom("test"), simulate: false, platform: "windows" });
  stages = [];
  pairedEvents = [];
  await hub.on("pairing_changed", (s) => stages.push(s));
  await hub.on("paired_changed", (p) => pairedEvents.push(p));
});

afterEach(() => {
  hub.dispose();
  vi.useRealTimers();
});

describe("start-up data", () => {
  it("has a phone online, a tablet offline and a laptop connecting", async () => {
    const paired = await hub.list_paired();
    expect(paired.map((d) => [d.device_type, d.state])).toEqual([
      ["phone", "online"],
      ["tablet", "offline"],
      ["laptop", "connecting"],
    ]);
    for (const d of paired) expect(d.id).toMatch(/^[0-9a-f]{64}$/);
  });

  it("discovers the unpaired nearby devices after a moment", async () => {
    expect((await hub.list_nearby()).filter((d) => !d.paired)).toHaveLength(0);
    await settleDiscovery();
    const unpaired = (await hub.list_nearby()).filter((d) => !d.paired);
    expect(unpaired.map((d) => d.name).sort()).toEqual(["Den desktop", "Old Inspiron"]);
  });

  it("brings the laptop online through a relay, then on a direct path", async () => {
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.laptopRelayAtMs + 1);
    let laptop = (await hub.list_paired()).find((d) => d.device_type === "laptop");
    expect([laptop?.state, laptop?.path]).toEqual(["online", "relay"]);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.laptopDirectAtMs - MOCK_TIMING.laptopRelayAtMs);
    laptop = (await hub.list_paired()).find((d) => d.device_type === "laptop");
    expect(laptop?.path).toBe("direct");
  });
});

describe("pairing by confirmation code", () => {
  it("goes connecting → awaiting_confirmation → waiting_for_peer → paired, and adds the device", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    expect(session).toMatchObject({ stage: "connecting", direction: "outgoing", method: "code", code: null });

    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    const awaiting = stages.at(-1);
    expect(awaiting?.stage).toBe("awaiting_confirmation");
    expect(awaiting?.code).toMatch(/^\d{6}$/);

    await hub.confirm_pairing(session.session_id, true);
    expect(stages.at(-1)?.stage).toBe("waiting_for_peer");

    await vi.advanceTimersByTimeAsync(MOCK_TIMING.peerAnswerMs);
    expect(stagesOf(session.session_id)).toEqual(["connecting", "awaiting_confirmation", "waiting_for_peer", "paired"]);

    const den = (await hub.list_paired()).find((d) => d.id === DEN);
    expect(den).toMatchObject({ name: "Den desktop", state: "connecting", capabilities: [] });
    expect((await hub.list_nearby()).find((d) => d.id === DEN)).toBeUndefined(); // not on a direct path yet

    await vi.advanceTimersByTimeAsync(MOCK_TIMING.firstConnectMs);
    const online = (await hub.list_paired()).find((d) => d.id === DEN);
    expect(online).toMatchObject({ state: "online", path: "direct" });
    expect(online?.capabilities.map((c) => c.id)).toEqual(["status", "clipboard", "notifications", "files", "link", "ring", "sms", "calls", "media", "storage", "screen"]);
  });

  it("ends as declined when I say the codes do not match", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    await hub.confirm_pairing(session.session_id, false);
    expect(stages.at(-1)).toMatchObject({ stage: "declined", error: null });
    expect((await hub.list_paired()).some((d) => d.id === DEN)).toBe(false);
  });

  it("ends as declined with a reason when the other device declines", async () => {
    await settleDiscovery();
    hub.setNextOutcome("decline");
    const session = await hub.pair_with_nearby(DEN);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    await hub.confirm_pairing(session.session_id, true);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.peerAnswerMs);
    expect(stages.at(-1)).toMatchObject({ stage: "declined", error: "declined on the other device" });
    expect(hub.getNextOutcome()).toBeNull(); // the override is used once
  });

  it("fails when the device cannot be reached", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(OLD_LAPTOP);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    expect(stagesOf(session.session_id)).toEqual(["connecting", "failed"]);
    expect(stages.at(-1)?.error).toMatch(/could not reach Old Inspiron/);
  });

  it("expires after 90 seconds when nobody answers the code", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    await vi.advanceTimersByTimeAsync(PAIRING_SESSION_TIMEOUT_MS - 1);
    expect(stages.at(-1)?.stage).toBe("awaiting_confirmation");
    await vi.advanceTimersByTimeAsync(1);
    expect(stages.at(-1)).toMatchObject({ session_id: session.session_id, stage: "expired" });
  });

  it("expires after 90 seconds when the other device never answers", async () => {
    await settleDiscovery();
    hub.setNextOutcome("no_answer");
    const session = await hub.pair_with_nearby(DEN);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    await hub.confirm_pairing(session.session_id, true);
    await vi.advanceTimersByTimeAsync(PAIRING_SESSION_TIMEOUT_MS);
    expect(stagesOf(session.session_id).at(-1)).toBe("expired");
    expect((await hub.list_paired()).some((d) => d.id === DEN)).toBe(false);
  });

  it("does not change a session after it has ended", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    await hub.confirm_pairing(session.session_id, false);
    const count = stages.length;
    await vi.advanceTimersByTimeAsync(PAIRING_SESSION_TIMEOUT_MS * 2);
    expect(stages.length).toBe(count);
    await expect(hub.confirm_pairing(session.session_id, true)).rejects.toThrow(/already ended/);
  });

  it("rejects an answer before the code is shown", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    await expect(hub.confirm_pairing(session.session_id, true)).rejects.toBeInstanceOf(HubError);
  });

  it("returns the running session instead of starting a second one", async () => {
    await settleDiscovery();
    const a = await hub.pair_with_nearby(DEN);
    const b = await hub.pair_with_nearby(DEN);
    expect(b.session_id).toBe(a.session_id);
  });

  it("refuses devices that are paired, unknown or not discovered yet", async () => {
    await expect(hub.pair_with_nearby(DEN)).rejects.toThrow(/no longer on this network/);
    await settleDiscovery();
    const phone = (await hub.list_paired())[0]!;
    await expect(hub.pair_with_nearby(phone.id)).rejects.toThrow(/already paired/);
    await expect(hub.pair_with_nearby("f".repeat(64))).rejects.toThrow(HubError);
  });

  it("can expire every open session on demand", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    hub.expireActiveSessions();
    expect(stagesOf(session.session_id).at(-1)).toBe("expired");
  });
});

describe("incoming requests", () => {
  it("are refused without a prompt while pairing is closed", async () => {
    expect(hub.simulateIncomingRequest("code")).toBeNull();
    expect(stages).toHaveLength(0);
  });

  it("show a code while pairing is open, and pair when accepted", async () => {
    await hub.set_pairing_open(true);
    const req = hub.simulateIncomingRequest("code");
    expect(req).toMatchObject({ direction: "incoming", stage: "awaiting_confirmation" });
    expect(req?.code).toMatch(/^\d{6}$/);
    await hub.confirm_pairing(req!.session_id, true);
    await vi.advanceTimersByTimeAsync(1000);
    expect(stagesOf(req!.session_id)).toEqual(["awaiting_confirmation", "waiting_for_peer", "paired"]);
    expect((await hub.list_paired()).some((d) => d.id === req!.peer.id)).toBe(true);
  });

  it("from a scanned code need an offer on screen", async () => {
    await hub.set_pairing_open(true);
    expect(hub.simulateIncomingRequest("token")).toBeNull();
    await hub.create_pairing_offer();
    const req = hub.simulateIncomingRequest("token");
    expect(req).toMatchObject({ method: "token", code: null, stage: "awaiting_confirmation" });
  });

  it("expire when ignored", async () => {
    await hub.set_pairing_open(true);
    const req = hub.simulateIncomingRequest("code")!;
    await vi.advanceTimersByTimeAsync(PAIRING_SESSION_TIMEOUT_MS);
    expect(stagesOf(req.session_id).at(-1)).toBe("expired");
  });
});

describe("pairing offers and tokens", () => {
  it("makes offers valid for two minutes", async () => {
    const offer = await hub.create_pairing_offer();
    expect(offer.expires_at - Date.now()).toBe(PAIRING_OFFER_TTL_MS);
    expect(offer.token).toMatch(/^axihub0:[0-9a-f]{64}:[a-z2-7]+:\d+:.+$/);
  });

  it("rejects text that is not a pairing code", async () => {
    await expect(hub.accept_pairing_token("hello")).rejects.toThrow(/not an AxiHub pairing code/);
    await expect(hub.accept_pairing_token("hello")).rejects.toMatchObject({ kind: "invalid_argument" });
  });

  it("rejects this device's own code", async () => {
    const offer = await hub.create_pairing_offer();
    await expect(hub.accept_pairing_token(offer.token)).rejects.toThrow(/own pairing code/);
  });

  it("pairs from another device's code without a compare step", async () => {
    const token = `axihub0:${"b".repeat(64)}:${"c".repeat(26)}:1795000000:Garage laptop`;
    // Wrapped and spaced, as a pasted token can be: the core removes all whitespace first.
    const session = await hub.accept_pairing_token(`  ${token.slice(0, 40)}\n${token.slice(40)}\n`);
    expect(session).toMatchObject({ method: "token", stage: "connecting", code: null });
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    expect(stages.at(-1)).toMatchObject({ stage: "waiting_for_peer", peer: { name: "Garage laptop" } });
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.peerAnswerMs);
    expect(stagesOf(session.session_id)).toEqual(["connecting", "waiting_for_peer", "paired"]);
  });
});

describe("device commands", () => {
  it("unpairs and announces the new list", async () => {
    const phone = (await hub.list_paired())[0]!;
    await hub.unpair(phone.id);
    expect(pairedEvents.at(-1)?.some((d) => d.id === phone.id)).toBe(false);
    await expect(hub.unpair(phone.id)).rejects.toThrow(/not paired/);
  });

  it("switches a capability off and on per device", async () => {
    const phone = (await hub.list_paired())[0]!;
    await hub.set_capability_enabled(phone.id, "status", false);
    expect(pairedEvents.at(-1)?.[0]?.disabled_capabilities).toEqual(["status"]);
    await hub.set_capability_enabled(phone.id, "status", true);
    expect(pairedEvents.at(-1)?.[0]?.disabled_capabilities).toEqual([]);
    await expect(hub.set_capability_enabled(phone.id, "teleport", true)).rejects.toThrow(/does not offer/);
  });

  it("pings online devices and refuses offline ones", async () => {
    const [phone, tablet] = await hub.list_paired();
    const pending = hub.ping(phone!.id);
    await vi.advanceTimersByTimeAsync(500);
    const result = await pending;
    expect(result.path).toBe("direct");
    expect(result.rtt_ms).toBeGreaterThan(0);
    await expect(hub.ping(tablet!.id)).rejects.toThrow(/offline/);
  });

  it("renames this device and tells the UI", async () => {
    const selves: string[] = [];
    await hub.on("self_changed", (s) => selves.push(s.name));
    const settings = await hub.update_settings({ device_name: "  Desk PC  " });
    expect(settings.device_name).toBe("Desk PC");
    expect(selves).toEqual(["Desk PC"]);
    await expect(hub.update_settings({ device_name: "   " })).rejects.toThrow(/cannot be empty/);
  });

  it("drops relayed devices when switched to local network only", async () => {
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.laptopRelayAtMs + 1);
    await hub.update_settings({ local_network_only: true });
    const laptop = (await hub.list_paired()).find((d) => d.device_type === "laptop");
    expect(laptop?.state).toBe("offline");
  });
});

describe("contract additions of 2026-11-13", () => {
  it("gives every session an expires_at 90 seconds after it began", async () => {
    await settleDiscovery();
    const outgoing = await hub.pair_with_nearby(DEN);
    expect(outgoing.expires_at).toBe(Date.now() + PAIRING_SESSION_TIMEOUT_MS);
    await hub.set_pairing_open(true);
    const incoming = hub.simulateIncomingRequest("code")!;
    expect(incoming.expires_at).toBe(Date.now() + PAIRING_SESSION_TIMEOUT_MS);
  });

  it("cancels a running outgoing session; it ends as cancelled and cannot be cancelled twice", async () => {
    await settleDiscovery();
    const session = await hub.pair_with_nearby(DEN);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    await hub.cancel_pairing(session.session_id);
    expect(stages.at(-1)).toMatchObject({ session_id: session.session_id, stage: "cancelled", error: null });
    await expect(hub.cancel_pairing(session.session_id)).rejects.toMatchObject({ kind: "not_found" });
    await vi.advanceTimersByTimeAsync(PAIRING_SESSION_TIMEOUT_MS * 2);
    expect(stagesOf(session.session_id).at(-1)).toBe("cancelled"); // the 90-second timer is gone
  });

  it("cancels an incoming session too, and an unknown one is not_found", async () => {
    await hub.set_pairing_open(true);
    const req = hub.simulateIncomingRequest("code")!;
    await hub.confirm_pairing(req.session_id, true);
    expect(stages.at(-1)?.stage).toBe("waiting_for_peer");
    await hub.cancel_pairing(req.session_id);
    expect(stages.at(-1)?.stage).toBe("cancelled");
    await expect(hub.cancel_pairing("nope")).rejects.toMatchObject({ kind: "not_found" });
  });

  it("lists the sessions that have not ended, oldest first", async () => {
    await settleDiscovery();
    expect(await hub.list_pairing_sessions()).toEqual([]);
    const a = await hub.pair_with_nearby(DEN);
    await hub.set_pairing_open(true);
    const b = hub.simulateIncomingRequest("code")!;
    expect((await hub.list_pairing_sessions()).map((s) => s.session_id)).toEqual([a.session_id, b.session_id]);
    await hub.cancel_pairing(a.session_id);
    expect((await hub.list_pairing_sessions()).map((s) => s.session_id)).toEqual([b.session_id]);
  });

  it("reports the pairing-open flag, false at start", async () => {
    expect(await hub.get_pairing_open()).toBe(false);
    await hub.set_pairing_open(true);
    expect(await hub.get_pairing_open()).toBe(true);
  });

  it("an incoming token request awaits confirmation with no code, and accepting pairs at once", async () => {
    await hub.set_pairing_open(true);
    const offer = await hub.create_pairing_offer();
    const req = hub.simulateIncomingRequest("token")!;
    expect(req).toMatchObject({ direction: "incoming", method: "token", stage: "awaiting_confirmation", code: null });
    expect(hub.simulateIncomingRequest("token")).toBeNull(); // the offer was single use and is gone
    await hub.confirm_pairing(req.session_id, true);
    expect(stagesOf(req.session_id)).toEqual(["awaiting_confirmation", "paired"]);
    expect((await hub.list_paired()).some((d) => d.id === req.peer.id)).toBe(true);
    expect(offer.token).toBeTruthy();
  });

  it("keeps the log buffer for a view opened later", async () => {
    await vi.advanceTimersByTimeAsync(1);
    const all = await hub.recent_logs(0);
    expect(all.some((l) => l.message.startsWith("Hub started"))).toBe(true);
    expect(await hub.recent_logs(1)).toHaveLength(1);
    expect((await hub.recent_logs(1))[0]).toEqual(all.at(-1));
  });

  it("shows this device's own status and capabilities", async () => {
    const me = await hub.get_self();
    expect(me.status).toMatchObject({ battery_percent: null, network: "ethernet" });
    expect(me.capabilities.map((c) => c.id)).toEqual(["status", "clipboard", "notifications", "files", "link", "ring", "sms", "calls", "media", "storage", "screen"]);
    // A computer shows other devices' notifications; it is not a source of its own (deferred).
    expect(me.capabilities.find((c) => c.id === "notifications")?.roles).toEqual(["sink"]);
  });

  it("knows a nearby device's platform only once it is paired", async () => {
    await settleDiscovery();
    const nearby = await hub.list_nearby();
    expect(nearby.find((d) => d.id === DEN)?.platform).toBeNull();
    expect(nearby.find((d) => d.paired)?.platform).toBe("android");
  });
});
