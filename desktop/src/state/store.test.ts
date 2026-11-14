import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { seededRandom } from "../api/mock/ids";
import { MOCK_TIMING, MockHub } from "../api/mock/MockHub";
import { HubStore } from "./store";

let hub: MockHub;
let store: HubStore;

beforeEach(async () => {
  vi.useFakeTimers();
  hub = new MockHub({ random: seededRandom("store"), simulate: false, platform: "linux" });
  store = new HubStore(hub);
  await store.start();
});

afterEach(() => {
  store.stopEvents();
  hub.dispose();
  vi.useRealTimers();
});

describe("HubStore", () => {
  it("loads everything and becomes ready", () => {
    const s = store.getState();
    expect(s.phase).toBe("ready");
    expect(s.self?.platform).toBe("linux");
    expect(s.paired).toHaveLength(3);
    expect(s.settings?.start_at_login).toBe(false);
  });

  it("collects log lines from events", async () => {
    await vi.advanceTimersByTimeAsync(1);
    expect(store.getState().logs.some((l) => l.message.startsWith("Hub started"))).toBe(true);
  });

  it("marks a device unseen when its state settles while another tab is open", async () => {
    const phone = store.getState().paired[0]!;
    store.setViewing(null);
    hub.toggleOnline(phone.id); // online → offline
    expect(store.getState().unseen[phone.id]).toBe(true);
    store.setViewing(phone.id);
    expect(store.getState().unseen[phone.id]).toBeUndefined();
  });

  it("does not mark the device being viewed", () => {
    const phone = store.getState().paired[0]!;
    store.setViewing(phone.id);
    hub.toggleOnline(phone.id);
    expect(store.getState().unseen[phone.id]).toBeUndefined();
  });

  it("never steps a session backwards when a command result arrives late", async () => {
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.discoveryMs[1] + 1);
    const den = store.getState().nearby.find((d) => !d.paired && d.name === "Den desktop")!;
    const returned = await hub.pair_with_nearby(den.id);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.connectMs);
    expect(store.getState().sessions[returned.session_id]?.session.stage).toBe("awaiting_confirmation");
    store.trackSession(returned); // the stale "connecting" value
    expect(store.getState().sessions[returned.session_id]?.session.stage).toBe("awaiting_confirmation");
  });

  it("reports a failed start with the hub's message", async () => {
    const broken = new MockHub({ simulate: false });
    broken.get_self = () => Promise.reject(new Error("Could not open the key store."));
    const s = new HubStore(broken);
    await s.start();
    expect(s.getState()).toMatchObject({ phase: "failed", startError: "Could not open the key store." });
    broken.dispose();
  });
});

describe("HubStore after a reload", () => {
  it("picks up running pairing sessions and the pairing-open flag", async () => {
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.discoveryMs[1] + 1);
    const den = store.getState().nearby.find((d) => !d.paired && d.name === "Den desktop")!;
    const started = await hub.pair_with_nearby(den.id);
    await hub.set_pairing_open(true);

    const reloaded = new HubStore(hub); // a new UI over the same hub
    await reloaded.start();
    expect(reloaded.getState().pairingOpen).toBe(true);
    expect(reloaded.getState().sessions[started.session_id]?.session).toMatchObject({ stage: "connecting", direction: "outgoing" });
    reloaded.stopEvents();
  });

  it("sets and mirrors the pairing-open flag", async () => {
    expect(store.getState().pairingOpen).toBe(false);
    await store.setPairingOpen(true);
    expect(store.getState().pairingOpen).toBe(true);
    expect(await hub.get_pairing_open()).toBe(true);
    await store.setPairingOpen(false);
    expect(store.getState().pairingOpen).toBe(false);
  });

  it("loads the core's log history once, next to the live lines", async () => {
    await vi.advanceTimersByTimeAsync(1);
    const before = store.getState().logs.length;
    await store.loadLogHistory();
    await store.loadLogHistory();
    expect(store.getState().logs.length).toBe(before); // nothing doubled
    expect(store.getState().logs.some((l) => l.message.startsWith("Hub started"))).toBe(true);
  });

  it("loads history that arrived before the UI was listening", async () => {
    const early = new MockHub({ simulate: false });
    await vi.advanceTimersByTimeAsync(1); // the mock logs its start-up lines now, with nobody subscribed
    const late = new HubStore(early);
    await late.start();
    expect(late.getState().logs).toHaveLength(0);
    await late.loadLogHistory();
    expect(late.getState().logs.some((l) => l.message.startsWith("Hub started"))).toBe(true);
    late.stopEvents();
    early.dispose();
  });

  it("ends a cancelled session as cancelled in the store", async () => {
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.discoveryMs[1] + 1);
    const den = store.getState().nearby.find((d) => !d.paired)!;
    const s = await hub.pair_with_nearby(den.id);
    await hub.cancel_pairing(s.session_id);
    expect(store.getState().sessions[s.session_id]?.session.stage).toBe("cancelled");
    store.dismissSession(s.session_id);
    expect(store.getState().sessions[s.session_id]).toBeUndefined();
  });
});

describe("HubStore, phase 2", () => {
  it("loads phase 2 state when this computer's hub implements it", () => {
    const s = store.getState();
    expect(s.clipboardSettings?.auto_send).toBe(true);
    expect(s.notificationSettings?.history_days).toBe(30);
    expect(s.fileSettings?.auto_accept).toBe(true);
    expect(s.lastClipboard?.kind).toBe("text");
    const phone = s.paired.find((d) => d.device_type === "phone")!;
    expect(s.activeNotifications[phone.id]).toHaveLength(4);
    expect(Object.keys(s.transfers)).toHaveLength(3);
  });

  it("never asks a hub without phase 2 for phase 2 state, and still starts", async () => {
    const plain = new MockHub({ simulate: false, phase2: false });
    const asked: string[] = [];
    for (const name of ["get_clipboard_settings", "get_notification_settings", "list_notifications", "list_transfers", "get_file_settings"] as const) {
      const original = plain[name].bind(plain) as (...a: unknown[]) => Promise<unknown>;
      (plain as unknown as Record<string, unknown>)[name] = (...args: unknown[]) => {
        asked.push(name);
        return original(...args);
      };
    }
    const s = new HubStore(plain);
    await s.start();
    expect(s.getState().phase).toBe("ready");
    expect(asked).toEqual([]);
    expect(s.getState().clipboardSettings).toBeNull();
    s.stopEvents();
    plain.dispose();
  });

  it("starts even when loading phase 2 fails", async () => {
    const broken = new MockHub({ simulate: false });
    broken.list_transfers = () => Promise.reject(new Error("no transfers today"));
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const s = new HubStore(broken);
    await s.start();
    expect(s.getState().phase).toBe("ready");
    expect(s.getState().notificationSettings).not.toBeNull();
    warn.mockRestore();
    s.stopEvents();
    broken.dispose();
  });

  it("keeps active notifications current and marks the device when something new arrives elsewhere", () => {
    const phone = store.getState().paired.find((d) => d.device_type === "phone")!;
    store.setViewing(null);
    hub.phase2!.simulateNotificationKind(phone.id, "message");
    expect(store.getState().activeNotifications[phone.id]).toHaveLength(5);
    expect(store.getState().unseen[phone.id]).toBe(true);
    hub.phase2!.simulateDismissOnSource(phone.id);
    expect(store.getState().activeNotifications[phone.id]).toHaveLength(4);
  });

  it("does not mark the device for backfill or for what is on screen", async () => {
    const tablet = store.getState().paired.find((d) => d.device_type === "tablet")!;
    store.setViewing(null);
    hub.toggleOnline(tablet.id);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.firstConnectMs + 10);
    store.setViewing(tablet.id);
    expect(store.getState().unseen[tablet.id]).toBeUndefined();
    store.setViewing(null);
    // Backfill arrived with the reconnect; the only unseen mark was the state change, cleared above.
    expect(store.getState().unseen[tablet.id]).toBeUndefined();
  });

  it("tracks transfers, links and rings", async () => {
    const phone = store.getState().paired.find((d) => d.device_type === "phone")!;
    const t = await hub.send_files(phone.id, ["/home/you/a.pdf"]);
    store.trackTransfer(t);
    expect(store.getState().transfers[t.id]?.state).toBe("offered");
    const links: string[] = [];
    store.onLink((l) => links.push(l.text));
    hub.phase2!.simulateIncomingLink(phone.id, "https://example.com");
    expect(links).toEqual(["https://example.com"]);
    expect(store.getState().links[0]).toMatchObject({ direction: "in", device: phone.id });
    hub.phase2!.simulateRingRequest(phone.id);
    expect(store.getState().incomingRing?.from).toBe(phone.id);
    hub.phase2!.simulateRingStopped(phone.id);
    expect(store.getState().incomingRing).toBeNull();
  });

  it("follows a ring this computer asked for from ring_state_changed, until it is stopped from either side", async () => {
    const phone = store.getState().paired.find((d) => d.device_type === "phone")!;
    await hub.ring(phone.id);
    expect(store.getState().ringing[phone.id]).toBeTypeOf("number");
    await hub.stop_ring(phone.id);
    expect(store.getState().ringing[phone.id]).toBeUndefined();
    await hub.ring(phone.id);
    hub.phase2!.simulateRingEndedOnDevice(phone.id);
    expect(store.getState().ringing[phone.id]).toBeUndefined();
    await hub.ring(phone.id);
    hub.toggleOnline(phone.id);
    expect(store.getState().ringing[phone.id]).toBeUndefined();
  });

  it("forgets finished transfers when the transfers_cleared event arrives", async () => {
    const before = Object.values(store.getState().transfers);
    expect(before.some((t) => t.state === "done")).toBe(true);
    const cleared = await store.clearFinishedTransfers();
    expect(cleared).toBe(before.filter((t) => ["done", "failed", "cancelled", "declined"].includes(t.state)).length);
    expect(Object.values(store.getState().transfers).every((t) => t.state === "offered" || t.state === "transferring")).toBe(true);
  });

  it("updates the last clipboard content as it arrives", () => {
    const phone = store.getState().paired.find((d) => d.device_type === "phone")!;
    hub.phase2!.simulateClipboard(phone.id);
    expect(store.getState().lastClipboard?.time).toBe(Date.now());
  });

  it("bumps the history version when a device's history changes in bulk", async () => {
    const phone = store.getState().paired.find((d) => d.device_type === "phone")!;
    await hub.clear_notification_history(phone.id);
    expect(store.getState().historyVersion[phone.id]).toBe(1);
  });
});
