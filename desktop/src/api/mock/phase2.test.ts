import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { HubEvents, NotificationItem, Transfer } from "../contract";
import { fakeDeviceId, seededRandom } from "./ids";
import { MOCK_TIMING, MockHub } from "./MockHub";
import { mockFileSize, PHASE2_TIMING } from "./phase2";

const PHONE = fakeDeviceId("phone");
const TABLET = fakeDeviceId("tablet");
const LAPTOP = fakeDeviceId("laptop");

let hub: MockHub;
let changes: HubEvents["notification_changed"][];
let historyChanged: string[];
let transfers: Transfer[];

beforeEach(async () => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-11-13T15:00:00Z"));
  hub = new MockHub({ random: seededRandom("p2"), simulate: false, platform: "windows" });
  changes = [];
  historyChanged = [];
  transfers = [];
  await hub.on("notification_changed", (e) => changes.push(e));
  await hub.on("notification_history_changed", (e) => historyChanged.push(e.source));
  await hub.on("transfer_changed", (t) => transfers.push(t));
});

afterEach(() => {
  hub.dispose();
  vi.useRealTimers();
});

const p2 = () => hub.phase2!;

describe("capabilities", () => {
  it("offers phase 2 on this computer as a notification sink only, and on the phone as a source", async () => {
    const me = await hub.get_self();
    expect(me.capabilities.find((c) => c.id === "notifications")?.roles).toEqual(["sink"]);
    const phone = (await hub.list_paired()).find((d) => d.id === PHONE)!;
    expect(phone.capabilities.find((c) => c.id === "notifications")?.roles).toContain("source");
  });

  it("can be started without phase 2, like a core that does not have it", async () => {
    const plain = new MockHub({ simulate: false, phase2: false });
    expect((await plain.get_self()).capabilities.map((c) => c.id)).toEqual(["status"]);
    await expect(plain.get_clipboard_settings()).rejects.toMatchObject({ kind: "failed" });
    plain.dispose();
  });
});

describe("notification history", () => {
  it("has days of history, newest first by seq, with active items on top", async () => {
    const all = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    expect(all.length).toBeGreaterThan(30);
    const seqs = all.map((i) => i.seq);
    expect(seqs).toEqual([...seqs].sort((a, b) => b - a));
    const oldest = Math.min(...all.map((i) => i.time));
    expect(Date.now() - oldest).toBeGreaterThan(5 * 86_400_000);
    const active = await hub.list_notifications(PHONE, "active", null, 50, null, null);
    expect(active.length).toBe(4);
    expect(active.every((i) => i.state === "active")).toBe(true);
  });

  it("pages with before_seq without gaps or repeats", async () => {
    const all = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    const seen: NotificationItem[] = [];
    let before: number | null = null;
    for (;;) {
      const page = await hub.list_notifications(PHONE, "all", before, 10, null, null);
      seen.push(...page);
      if (page.length < 10) break;
      before = page[page.length - 1]!.seq;
    }
    expect(seen.map((i) => i.key)).toEqual(all.map((i) => i.key));
  });

  it("searches title, text and app name, and filters by app", async () => {
    const lena = await hub.list_notifications(PHONE, "all", null, 500, "lena", null);
    expect(lena.length).toBeGreaterThan(0);
    expect(lena.every((i) => `${i.title} ${i.text} ${i.app_name}`.toLowerCase().includes("lena"))).toBe(true);
    const sms = await hub.list_notifications(PHONE, "all", null, 500, null, "com.google.android.apps.messaging");
    expect(sms.length).toBeGreaterThan(0);
    expect(new Set(sms.map((i) => i.app_name))).toEqual(new Set(["Messages"]));
  });

  it("never stores an app set to Off, and stores No history apps only while active", async () => {
    const all = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    expect(all.some((i) => i.app_name === "Instagram")).toBe(false);
    expect(all.filter((i) => i.app_name === "Bank").every((i) => i.state === "active")).toBe(true);

    p2().simulateNotificationKind(PHONE, "off");
    expect(changes).toHaveLength(0);

    p2().simulateNotificationKind(PHONE, "no_history");
    const posted = changes.at(-1)!;
    expect(posted).toMatchObject({ is_new: true, backfill: false, stored: true, present: true, item: { app_name: "Bank", state: "active" } });
    await hub.notification_dismiss(PHONE, posted.item.key);
    expect(changes.at(-1)).toMatchObject({ stored: false, present: false, item: { key: posted.item.key, state: "dismissed" } });
    const after = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    expect(after.some((i) => i.key === posted.item.key)).toBe(false);
  });

  it("lists the apps in a device's stored history with counts, without apps that are Off", async () => {
    const apps = await hub.list_notification_history_apps(PHONE);
    expect(apps.map((a) => a.app_name)).toEqual([...apps.map((a) => a.app_name)].sort((a, b) => a.localeCompare(b)));
    expect(apps.some((a) => a.app_name === "Instagram")).toBe(false);
    const all = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    for (const a of apps) expect(a.count).toBe(all.filter((i) => i.app_id === a.app_id).length);
  });

  it("presents only what the core would: not backfill, not from a silent device, not with pop-ups off", async () => {
    p2().simulateNotificationKind(PHONE, "message");
    expect(changes.at(-1)).toMatchObject({ is_new: true, stored: true, present: true });
    await hub.update_notification_settings({ silent_devices: [PHONE] });
    expect((await hub.get_notification_settings()).silent_devices).toEqual([PHONE]);
    p2().simulateNotificationKind(PHONE, "message");
    expect(changes.at(-1)).toMatchObject({ is_new: true, stored: true, present: false });
    await hub.update_notification_settings({ silent_devices: [], show_from_others: false });
    p2().simulateNotificationKind(PHONE, "message");
    expect(changes.at(-1)).toMatchObject({ present: false });
    hub.toggleOnline(TABLET);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.firstConnectMs + 10);
    expect(changes.filter((c) => c.item.source === TABLET).every((c) => c.backfill && !c.present)).toBe(true);
  });

  it("serves an icon for apps that have one, and none for the others", async () => {
    const withIcon = (await hub.list_notifications(PHONE, "all", null, 500, null, null)).find((i) => i.app_name === "WhatsApp")!;
    expect(withIcon.icon).toBeTruthy();
    expect(await hub.notification_icon_url(withIcon.icon!)).toMatch(/^data:image\/svg\+xml/);
    const without = (await hub.list_notifications(PHONE, "all", null, 500, null, null)).find((i) => i.app_name === "Messages")!;
    expect(without.icon).toBeNull();
  });

  it("keeps the tablet's history readable while it is offline", async () => {
    const tablet = (await hub.list_paired()).find((d) => d.id === TABLET)!;
    expect(tablet.state).toBe("offline");
    expect((await hub.list_notifications(TABLET, "all", null, 100, null, null)).length).toBeGreaterThan(5);
  });

  it("clears this computer's copy and says so", async () => {
    await hub.clear_notification_history(PHONE);
    const left = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    expect(left.every((i) => i.state === "active")).toBe(true);
    expect(historyChanged).toEqual([PHONE]);
  });

  it("expires history when the retention gets shorter", async () => {
    await hub.update_notification_settings({ history_days: 2 });
    const left = await hub.list_notifications(PHONE, "all", null, 500, null, null);
    expect(left.every((i) => i.state === "active" || Date.now() - i.time <= 2 * 86_400_000)).toBe(true);
    expect(historyChanged).toContain(PHONE);
    await expect(hub.update_notification_settings({ history_days: 0 })).rejects.toMatchObject({ kind: "invalid_argument" });
  });
});

describe("notification actions", () => {
  it("replies through the phone, which then clears the notification", async () => {
    const [item] = (await hub.list_notifications(PHONE, "active", null, 50, null, null)).filter((i) => i.actions.some((a) => a.input));
    await expect(hub.notification_action(PHONE, item!.key, "reply", "  ")).rejects.toMatchObject({ kind: "invalid_argument" });
    const pending = hub.notification_action(PHONE, item!.key, "reply", "On my way");
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.actionMs);
    await pending;
    expect(changes.at(-1)?.item).toMatchObject({ key: item!.key, state: "dismissed" });
  });

  it("refuses replies while the device is offline, but remembers a dismissal for later", async () => {
    const [item] = await hub.list_notifications(TABLET, "active", null, 50, null, null);
    await expect(hub.notification_action(TABLET, item!.key, "reply", "Hi")).rejects.toMatchObject({ kind: "unreachable" });
    await hub.notification_dismiss(TABLET, item!.key);
    expect(changes.at(-1)?.item).toMatchObject({ key: item!.key, state: "dismissed" });
    const logs: string[] = [];
    await hub.on("log", (l) => logs.push(l.message));
    hub.toggleOnline(TABLET);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.firstConnectMs + 10);
    expect(logs.some((l) => l.startsWith("Delivered 1 dismissal"))).toBe(true);
  });

  it("backfills what was missed on reconnect without presenting it as new", async () => {
    hub.toggleOnline(TABLET);
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.firstConnectMs + 10);
    const backfilled = changes.filter((c) => c.item.source === TABLET);
    expect(backfilled.length).toBeGreaterThan(0);
    expect(backfilled.every((c) => c.backfill)).toBe(true);
    expect(historyChanged).toContain(TABLET);
  });

  it("turns an unanswered call into a missed call", async () => {
    p2().simulateNotificationKind(PHONE, "call");
    const call = changes.at(-1)!.item;
    expect(call.title).toBe("Incoming call");
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.callRingsMs + 10);
    expect(changes.some((c) => c.item.key === call.key && c.item.state === "dismissed")).toBe(true);
    expect(changes.at(-1)).toMatchObject({ is_new: true, item: { title: "Missed call" } });
  });

  it("takes nothing from a device whose notifications are switched off", async () => {
    await hub.set_capability_enabled(PHONE, "notifications", false);
    p2().simulateNotificationKind(PHONE, "message");
    expect(changes).toHaveLength(0);
  });
});

describe("clipboard", () => {
  it("receives content, applying it per the setting, and remembers the last", async () => {
    const received: HubEvents["clipboard_received"][] = [];
    await hub.on("clipboard_received", (e) => received.push(e));
    p2().simulateClipboard(PHONE);
    expect(received[0]).toMatchObject({ from: PHONE, apply: true, content: { kind: "text", origin: PHONE } });
    await hub.update_clipboard_settings({ auto_apply: false });
    p2().simulateClipboard(PHONE);
    expect(received[1]?.apply).toBe(false);
    expect((await hub.get_last_clipboard())?.text).toBe(received[1]?.content.text);
  });

  it("skips images over the size limit and content from a device switched off", async () => {
    const received: unknown[] = [];
    await hub.on("clipboard_received", (e) => received.push(e));
    await hub.update_clipboard_settings({ max_image_bytes: 1000 });
    p2().simulateClipboard(PHONE, "image");
    await hub.set_capability_enabled(PHONE, "clipboard", false);
    p2().simulateClipboard(PHONE);
    expect(received).toHaveLength(0);
  });

  it("sends this computer's clipboard to an online device only", async () => {
    await hub.send_clipboard(PHONE);
    expect((await hub.get_last_clipboard())?.origin).toBe((await hub.get_self()).id);
    await expect(hub.send_clipboard(TABLET)).rejects.toMatchObject({ kind: "unreachable" });
  });
});

describe("files and links", () => {
  it("starts with a received, a failed and a cancelled transfer", async () => {
    const list = await hub.list_transfers();
    expect(list.map((t) => t.state).sort()).toEqual(["cancelled", "done", "failed"]);
  });

  it("sends one transfers_cleared with the removed ids, and none when nothing was removed", async () => {
    const cleared: string[][] = [];
    await hub.on("transfers_cleared", (e) => cleared.push(e.ids));
    const before = (await hub.list_transfers()).map((t) => t.id).sort();
    await hub.clear_finished_transfers();
    expect(cleared).toHaveLength(1);
    expect([...cleared[0]!].sort()).toEqual(before);
    await hub.clear_finished_transfers();
    expect(cleared).toHaveLength(1);
  });

  it("forgets finished transfers and says how many", async () => {
    expect(await hub.clear_finished_transfers()).toBe(3);
    expect(await hub.list_transfers()).toEqual([]);
    expect(await hub.clear_finished_transfers()).toBe(0);
  });

  it("keeps open_links in the file settings", async () => {
    expect((await hub.get_file_settings()).open_links).toBe(false);
    expect((await hub.update_file_settings({ open_links: true })).open_links).toBe(true);
  });

  it("offers, then sends with progress at most four times a second, then finishes", async () => {
    const t = await hub.send_files(PHONE, ["C:\\x\\report.pdf"]);
    expect(t).toMatchObject({ state: "offered", direction: "outgoing", bytes_total: mockFileSize("report.pdf") });
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.acceptMs + 10);
    expect(transfers.at(-1)?.state).toBe("transferring");
    const before = transfers.length;
    await vi.advanceTimersByTimeAsync(1000);
    expect(transfers.length - before).toBeLessThanOrEqual(4);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(transfers.at(-1)).toMatchObject({ id: t.id, state: "done" });
    expect(transfers.at(-1)!.bytes_done).toBe(transfers.at(-1)!.bytes_total);
  });

  it("fails a file named to fail, cancels on request, and fails when the device drops", async () => {
    const failing = await hub.send_files(PHONE, ["C:\\x\\please-fail.zip"]);
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.acceptMs + 30_000);
    expect(transfers.filter((t) => t.id === failing.id).at(-1)).toMatchObject({ state: "failed" });

    const big = await hub.send_files(PHONE, ["C:\\x\\movie.mp4"]);
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.acceptMs + 500);
    await hub.cancel_transfer(big.id);
    expect(transfers.at(-1)).toMatchObject({ id: big.id, state: "cancelled" });
    await expect(hub.cancel_transfer(big.id)).rejects.toMatchObject({ kind: "not_found" });

    const other = await hub.send_files(PHONE, ["C:\\x\\movie2.mp4"]);
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.acceptMs + 500);
    hub.toggleOnline(PHONE);
    expect(transfers.at(-1)).toMatchObject({ id: other.id, state: "failed" });
  });

  it("sends folders as their files and refuses offline devices", async () => {
    const t = await hub.send_files(LAPTOP, ["C:\\x\\holiday"]).catch((e) => e);
    expect(t).toMatchObject({ kind: "unreachable" }); // the laptop is still connecting
    await vi.advanceTimersByTimeAsync(MOCK_TIMING.laptopRelayAtMs + 10);
    const folder = await hub.send_files(LAPTOP, ["C:\\x\\holiday"]);
    expect(folder.items.length).toBeGreaterThan(1);
    expect(folder.items.every((i) => i.name.startsWith("holiday/"))).toBe(true);
  });

  it("waits for an answer when asked, and saves accepted files without overwriting", async () => {
    const offer = p2().simulateIncomingTransfer(PHONE, { ask: true, names: ["IMG_20261112_184512.jpg"] })!;
    expect(offer.state).toBe("offered");
    await hub.accept_transfer(offer.id);
    await vi.advanceTimersByTimeAsync(5000);
    const done = transfers.filter((t) => t.id === offer.id).at(-1)!;
    expect(done.state).toBe("done");
    // The same name was received before (the starting transfer), so this one gets a number.
    expect(done.saved_paths[0]).toMatch(/IMG_20261112_184512 \(1\)\.jpg$/);

    const declined = p2().simulateIncomingTransfer(PHONE, { ask: true })!;
    await hub.decline_transfer(declined.id);
    expect(transfers.at(-1)).toMatchObject({ id: declined.id, state: "declined" });
  });

  it("can have the other side decline", async () => {
    p2().setDeclineNext(true);
    const t = await hub.send_files(PHONE, ["C:\\x\\a.txt"]);
    await vi.advanceTimersByTimeAsync(PHASE2_TIMING.acceptMs + 10);
    expect(transfers.at(-1)).toMatchObject({ id: t.id, state: "declined" });
  });

  it("sends and receives links", async () => {
    const links: HubEvents["link_received"][] = [];
    await hub.on("link_received", (l) => links.push(l));
    const sending = hub.send_link(PHONE, "https://example.com");
    await vi.advanceTimersByTimeAsync(300);
    await sending;
    await expect(hub.send_link(PHONE, "   ")).rejects.toMatchObject({ kind: "invalid_argument" });
    p2().simulateIncomingLink(PHONE);
    expect(links[0]?.from).toBe(PHONE);
  });
});

describe("ring", () => {
  it("reports whether a device rings: started, stopped here, silenced there, or lost", async () => {
    const states: boolean[] = [];
    await hub.on("ring_state_changed", (e) => states.push(e.ringing));
    await hub.ring(PHONE);
    await hub.stop_ring(PHONE);
    await hub.ring(PHONE);
    p2().simulateRingEndedOnDevice(PHONE);
    await hub.ring(PHONE);
    hub.toggleOnline(PHONE);
    expect(states).toEqual([true, false, true, false, true, false]);
    p2().simulateRingEndedOnDevice(PHONE);
    expect(states).toHaveLength(6);
  });

  it("rings online devices only and passes on ring requests", async () => {
    await hub.ring(PHONE);
    await hub.stop_ring(PHONE);
    await expect(hub.ring(TABLET)).rejects.toMatchObject({ kind: "unreachable" });
    const events: string[] = [];
    await hub.on("ring_requested", () => events.push("requested"));
    await hub.on("ring_stopped", () => events.push("stopped"));
    p2().simulateRingRequest(PHONE);
    p2().simulateRingStopped(PHONE);
    expect(events).toEqual(["requested", "stopped"]);
  });
});
